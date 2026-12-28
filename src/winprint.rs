//! GDI print jobs and previews use the same portrait A4 report commands.

mod pdf;
mod render;
#[cfg(test)]
mod tests;

use std::ptr::null;

use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_CANCELLED, ERROR_PRINT_CANCELLED, GetLastError, GlobalFree, HWND, SetLastError,
        },
        Graphics::Gdi::*,
        Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
        System::Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        UI::Controls::Dialogs::*,
    },
    core::w,
};

use crate::report::{Page, Rect};
pub use pdf::render_pdf;
pub use render::preview;

// Report coordinates are tenths of a millimetre. Content has a 10 mm inset.
const WIDTH: i32 = 2100;
const HEIGHT: i32 = 2970;
const MARGIN: i32 = 100;

struct Dc(HDC);

impl Drop for Dc {
    fn drop(&mut self) {
        unsafe { DeleteDC(self.0) };
    }
}

struct Dialog(PRINTDLGW);

impl Drop for Dialog {
    fn drop(&mut self) {
        for handle in [self.0.hDevNames, self.0.hDevMode] {
            if !handle.is_null() {
                unsafe { GlobalFree(handle) };
            }
        }
    }
}

/// Returns true when Windows accepts the job, false for user cancellation.
pub fn print(owner: isize, pages: &[Page]) -> Result<bool, String> {
    if pages.is_empty() {
        return Err("There are no pages to print.".into());
    }
    let mut dialog = Dialog(PRINTDLGW {
        lStructSize: size_of::<PRINTDLGW>() as u32,
        hwndOwner: owner as HWND,
        Flags: PD_RETURNDC
            | PD_USEDEVMODECOPIESANDCOLLATE
            | PD_NOSELECTION
            | PD_NOPAGENUMS
            | PD_HIDEPRINTTOFILE,
        nCopies: 1,
        ..Default::default()
    });
    if unsafe { PrintDlgW(&mut dialog.0) } == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(false),
            PDERR_NODEVICES | PDERR_NODEFAULTPRN => {
                Err("Set up a printer in Windows before printing.".into())
            }
            code => Err(format!(
                "Windows could not open the print dialog (0x{code:04X})."
            )),
        };
    }

    let mut dc = Dc(dialog.0.hDC);
    let handle = dialog.0.hDevMode;
    if dc.0.is_null() || unsafe { GlobalSize(handle) } < size_of::<DEVMODEW>() {
        return Err("The printer did not provide page settings.".into());
    }
    // Change only the job's DEVMODE, retaining the driver's private settings,
    // including any copies selected in the dialog.
    let mode = unsafe { GlobalLock(handle) }.cast::<DEVMODEW>();
    if mode.is_null() {
        return Err("Windows could not read the printer settings.".into());
    }
    let reset = unsafe {
        set_a4(&mut *mode);
        let result = ResetDCW(dc.0, mode);
        GlobalUnlock(handle);
        result
    };
    if reset.is_null() {
        return Err("The selected printer could not be set to A4 portrait.".into());
    }
    dc.0 = reset;
    Ok(submit(&dc, pages, null(), || false)?.is_some())
}

fn set_a4(mode: &mut DEVMODEW) {
    mode.dmFields &= !(DM_PAPERWIDTH | DM_PAPERLENGTH | DM_FORMNAME);
    mode.dmFields |= DM_PAPERSIZE | DM_ORIENTATION;
    mode.Anonymous1.Anonymous1.dmPaperSize = DMPAPER_A4 as i16;
    mode.Anonymous1.Anonymous1.dmOrientation = DMORIENT_PORTRAIT as i16;
}

fn printer_page(dc: &Dc) -> Result<Rect, String> {
    let caps = |index: u32| unsafe { GetDeviceCaps(dc.0, index as i32) };
    let (w, h) = (caps(PHYSICALWIDTH), caps(PHYSICALHEIGHT));
    // Some drivers silently substitute a different paper size. Check it
    // before starting the job, allowing 1 mm for device rounding.
    let matches = |pixels: i32, dpi: i32, units: i32| {
        dpi > 0 && (pixels as f64 * 254.0 / dpi as f64 - units as f64).abs() <= 10.0
    };
    if !matches(w, caps(LOGPIXELSX), WIDTH) || !matches(h, caps(LOGPIXELSY), HEIGHT) {
        return Err("The selected printer did not confirm A4 portrait paper.".into());
    }
    fit_page(
        w,
        h,
        Rect {
            x: caps(PHYSICALOFFSETX),
            y: caps(PHYSICALOFFSETY),
            w: caps(HORZRES),
            h: caps(VERTRES),
        },
    )
}

// A printer DC starts at the printable origin. Preserve the physical page
// position where possible, shifting or shrinking only for wider hard margins.
fn fit_page(w: i32, h: i32, printable: Rect) -> Result<Rect, String> {
    if printable.w <= 0 || printable.h <= 0 || printable.x < 0 || printable.y < 0 {
        return Err("The printer did not provide a printable area.".into());
    }
    let fit = |size: i32, available: i32, units: i32| {
        available as f64 / size as f64 * units as f64 / (units - 2 * MARGIN) as f64
    };
    let scale = 1.0_f64
        .min(fit(w, printable.w, WIDTH))
        .min(fit(h, printable.h, HEIGHT));
    let place = |size: i32, start: i32, available: i32, units: i32| {
        let scaled = (size as f64 * scale).floor() as i32;
        let inset = (scaled * MARGIN + units / 2) / units;
        let origin = (size - scaled) / 2 - start;
        (origin.clamp(-inset, available - scaled + inset), scaled)
    };
    let (x, w) = place(w, printable.x, printable.w, WIDTH);
    let (y, h) = place(h, printable.y, printable.h, HEIGHT);
    Ok(Rect { x, y, w, h })
}

struct Job<'a> {
    dc: &'a Dc,
    finished: bool,
}

impl Drop for Job<'_> {
    fn drop(&mut self) {
        if !self.finished {
            unsafe { AbortDoc(self.dc.0) };
        }
    }
}

// StartDocW supplies the queue ID. A virtual printer may still be working
// on that job after EndDoc succeeds.
fn submit(
    dc: &Dc,
    pages: &[Page],
    output: *const u16,
    cancelled: impl Fn() -> bool,
) -> Result<Option<u32>, String> {
    let paper = printer_page(dc)?;
    let info = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: w!("Store List Helper"),
        lpszOutput: output,
        ..Default::default()
    };
    let Some(id) = step("start the print job", || unsafe { StartDocW(dc.0, &info) })? else {
        return Ok(None);
    };
    let mut job = Job {
        dc,
        finished: false,
    };
    for page in pages {
        if cancelled() || step("start a page", || unsafe { StartPage(dc.0) })?.is_none() {
            return Ok(None);
        }
        render::draw(dc, paper, page)?;
        if step("finish a page", || unsafe { EndPage(dc.0) })?.is_none() {
            return Ok(None);
        }
    }
    job.finished =
        !cancelled() && step("finish the print job", || unsafe { EndDoc(dc.0) })?.is_some();
    Ok(job.finished.then_some(id))
}

fn step(action: &str, run: impl FnOnce() -> i32) -> Result<Option<u32>, String> {
    unsafe { SetLastError(0) };
    let result = run();
    if result > 0 {
        return Ok(Some(result as u32));
    }
    let code = unsafe { GetLastError() };
    if result == SP_USERABORT || matches!(code, ERROR_CANCELLED | ERROR_PRINT_CANCELLED) {
        return Ok(None);
    }
    let detail = if code == 0 {
        format!("printer status {result}")
    } else {
        std::io::Error::from_raw_os_error(code as i32).to_string()
    };
    Err(format!("Windows could not {action} ({detail})."))
}
