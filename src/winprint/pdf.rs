//! Use the same A4 Windows print job for a saved PDF and a mail attachment.
use super::{Dc, Page, set_a4, submit};
use std::{
    fs::File,
    io::{self, Read},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
    ptr::null,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::ERROR_SHARING_VIOLATION,
        Graphics::{
            Gdi::{CreateDCW, DEVMODEW, DM_SPECVERSION},
            Printing::{ClosePrinter, JOB_CONTROL_DELETE, OpenPrinterW, PRINTER_HANDLE, SetJobW},
        },
        Storage::FileSystem::FILE_SHARE_READ,
    },
    core::w,
};

const PRINTER: *const u16 = w!("Microsoft Print to PDF");

pub fn render_pdf(pages: &[Page], cancel: &AtomicBool) -> Result<Option<Vec<u8>>, String> {
    if pages.is_empty() {
        return Err("There are no pages to export.".into());
    }
    let cancelled = || cancel.load(Ordering::Relaxed);
    if cancelled() {
        return Ok(None);
    }
    // The spooler may keep writing after EndDoc. Never give it the user's
    // destination, even when that file doesn't exist yet.
    let dir = tempfile::tempdir().map_err(|e| format!("Cannot prepare a temporary PDF. {e}"))?;
    let path = dir.path().join("lists.pdf");
    let result = render_to(&path, pages, cancelled);
    if let Err(error) = dir.close() {
        let status = result.err().unwrap_or_else(|| "PDF export stopped.".into());
        return Err(format!(
            "{status} Could not remove the temporary PDF at {}. {error}",
            path.display()
        ));
    }
    result
}

fn render_to(
    path: &Path,
    pages: &[Page],
    cancelled: impl Fn() -> bool,
) -> Result<Option<Vec<u8>>, String> {
    let output: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        dmSpecVersion: DM_SPECVERSION as u16,
        ..Default::default()
    };
    set_a4(&mut mode);
    let dc = Dc(unsafe { CreateDCW(w!("WINSPOOL"), PRINTER, null(), &mode) });
    if dc.0.is_null() {
        return Err(
            "Enable Microsoft Print to PDF in Windows and check the Print Spooler, then try again."
                .into(),
        );
    }
    if cancelled() {
        return Ok(None);
    }
    let Some(id) = submit(&dc, pages, output.as_ptr(), &cancelled)? else {
        return Ok(None);
    };
    drop(dc);
    match read_finished(path, Duration::from_secs(30), &cancelled) {
        Ok(Some(_)) if cancelled() => Ok(None),
        Ok(Some(bytes)) => prepare_pdf(bytes, pages.len()).map(Some),
        incomplete => {
            // A paused printer can retain the whole document. Cancel only
            // this export, using the ID returned by our own StartDocW call.
            cancel_job(id)?;
            incomplete
        }
    }
}

fn cancel_job(id: u32) -> Result<(), String> {
    let mut printer = PRINTER_HANDLE::default();
    if unsafe { OpenPrinterW(PRINTER, &mut printer, null()) } != 0 {
        let removed = unsafe { SetJobW(printer, id, 0, null(), JOB_CONTROL_DELETE) };
        unsafe { ClosePrinter(printer) };
        if removed != 0 {
            return Ok(());
        }
    }
    Err(format!(
        "Could not confirm cancellation of PDF job {id}. Check the Microsoft Print to PDF queue."
    ))
}

fn read_finished(
    path: &Path,
    timeout: Duration,
    cancelled: impl Fn() -> bool,
) -> Result<Option<Vec<u8>>, String> {
    let start = Instant::now();
    let mut bytes = Vec::new();
    loop {
        // Deny write sharing so an unfinished spool file cannot be published.
        match File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)
        {
            Ok(mut file) => {
                bytes.clear();
                file.read_to_end(&mut bytes)
                    .map_err(|e| format!("Cannot read the temporary PDF. {e}"))?;
                if bytes.starts_with(b"%PDF-") && bytes.trim_ascii_end().ends_with(b"%%EOF") {
                    return Ok(Some(bytes));
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::NotFound
                    || e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => {}
            Err(e) => return Err(format!("Cannot open the temporary PDF. {e}")),
        }
        if cancelled() {
            return Ok(None);
        }
        if start.elapsed() >= timeout {
            return Err("Windows did not finish the PDF in time. Check the Microsoft Print to PDF queue and try again.".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn prepare_pdf(mut bytes: Vec<u8>, pages: usize) -> Result<Vec<u8>, String> {
    let mut doc = pdf_extract::Document::load_mem(&bytes)
        .map_err(|e| format!("Windows created an unreadable PDF. {e}"))?;
    if doc.get_pages().len() != pages {
        return Err("The PDF page count does not match the selected lists. Try again.".into());
    }
    // Print to PDF inserts the Windows account name as Author. Remove the
    // information dictionary and its backing object before saving or mailing.
    if doc.trailer.remove(b"Info").is_some() {
        doc.prune_objects();
        bytes.clear();
        doc.save_to(&mut bytes)
            .map_err(|e| format!("Cannot finish the PDF. {e}"))?;
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_and_invalid_files_never_reach_save_or_email() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not ready.pdf");
        assert!(read_finished(&path, Duration::ZERO, || false).is_err());
        std::fs::write(&path, b"%PDF-1.7\npartial").unwrap();
        assert!(read_finished(&path, Duration::ZERO, || false).is_err());
        assert_eq!(read_finished(&path, Duration::ZERO, || true), Ok(None));
        std::fs::write(&path, b"%PDF-1.7\nbroken\n%%EOF\n").unwrap();
        let bytes = read_finished(&path, Duration::ZERO, || false)
            .unwrap()
            .unwrap();
        assert!(prepare_pdf(bytes, 1).is_err());
    }
}
