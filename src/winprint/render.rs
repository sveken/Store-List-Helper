use std::ptr::null_mut;

use windows_sys::{
    Win32::{
        Foundation::{RECT, SIZE},
        Graphics::Gdi::*,
    },
    core::w,
};

use super::{Dc, HEIGHT, Page, Rect, WIDTH};
use crate::report::{Align, Command, TextStyle};

// Bitmaps and fonts must be deselected before they can be deleted.
struct Selected<'a> {
    dc: &'a Dc,
    object: HGDIOBJ,
    previous: HGDIOBJ,
}

impl<'a> Selected<'a> {
    fn new(dc: &'a Dc, object: HGDIOBJ) -> Result<Self, String> {
        if object.is_null() {
            return Err("Windows could not create a drawing object.".into());
        }
        let previous = unsafe { SelectObject(dc.0, object) };
        if previous.is_null() {
            unsafe { DeleteObject(object) };
            return Err("Windows could not select a drawing object.".into());
        }
        Ok(Self {
            dc,
            object,
            previous,
        })
    }

    fn font(dc: &'a Dc, size: i32, bold: bool, italic: bool) -> Result<Self, String> {
        let font = unsafe {
            CreateFontW(
                -size,
                0,
                0,
                0,
                if bold { FW_BOLD } else { FW_NORMAL } as i32,
                u32::from(italic),
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                DEFAULT_PITCH as u32,
                w!("Segoe UI"),
            )
        };
        Self::new(dc, font)
    }
}

impl Drop for Selected<'_> {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc.0, self.previous);
            DeleteObject(self.object);
        }
    }
}

pub fn preview(page: &Page, width: usize) -> Result<Vec<u8>, String> {
    let invalid = "Invalid preview dimensions.";
    let w = i32::try_from(width).map_err(|_| invalid)?;
    let h = w
        .checked_mul(HEIGHT)
        .and_then(|n| n.checked_add(WIDTH / 2))
        .ok_or(invalid)?
        / WIDTH;
    let len = w
        .checked_mul(h)
        .and_then(|n| n.checked_mul(4))
        .filter(|n| *n > 0)
        .ok_or(invalid)? as usize;
    let dc = Dc(unsafe { CreateCompatibleDC(null_mut()) });
    if dc.0.is_null() {
        return Err("Windows could not create a preview surface.".into());
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top down, matching the UI
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = null_mut();
    let bitmap = unsafe { CreateDIBSection(dc.0, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
    let _bitmap = Selected::new(&dc, bitmap)?;
    if bits.is_null() {
        return Err("Windows did not allocate preview pixels.".into());
    }
    // The live 32-bit DIB has a stride of exactly 4 * w. Initialise it to
    // white, then flush GDI before accessing the pixels again from Rust.
    unsafe { bits.cast::<u8>().write_bytes(255, len) };
    draw(&dc, Rect { x: 0, y: 0, w, h }, page)?;
    if unsafe { GdiFlush() } == 0 {
        return Err("Windows could not finish drawing the preview.".into());
    }
    let mut rgba = unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), len) }.to_vec();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2); // BGRX to RGBA
        pixel[3] = 255;
    }
    Ok(rgba)
}

pub(super) fn draw(dc: &Dc, paper: Rect, page: &Page) -> Result<(), String> {
    let x = |v: i32| paper.x + (v * paper.w + WIDTH / 2) / WIDTH;
    let y = |v: i32| paper.y + (v * paper.h + HEIGHT / 2) / HEIGHT;
    let bounds = |r: Rect| RECT {
        left: x(r.x),
        top: y(r.y),
        right: x(r.x + r.w).max(x(r.x) + 1),
        bottom: y(r.y + r.h).max(y(r.y) + 1),
    };
    if unsafe { SetBkMode(dc.0, TRANSPARENT as i32) } == 0 {
        return Err("Windows could not prepare the page.".into());
    }
    for command in &page.commands {
        match command {
            Command::Fill { rect, rgb } => {
                // Some print drivers replay every DC_BRUSH fill in the final colour.
                // A solid brush records the intended shade with each rectangle.
                let [r, g, b] = *rgb;
                let brush = unsafe { CreateSolidBrush(u32::from_le_bytes([r, g, b, 0])) };
                if brush.is_null() {
                    return Err("Windows could not create a page brush.".into());
                }
                let filled = unsafe { FillRect(dc.0, &bounds(*rect), brush) };
                unsafe { DeleteObject(brush) };
                if filled == 0 {
                    return Err("Windows could not draw a page background or rule.".into());
                }
            }
            Command::Text {
                rect,
                text,
                height,
                style,
                align,
                gray,
            } => {
                if text.is_empty() {
                    continue;
                }
                if unsafe { SetTextColor(dc.0, u32::from(*gray) * 0x010101) } == CLR_INVALID {
                    return Err("Windows could not set the text colour.".into());
                }
                draw_text(dc, bounds(*rect), text, y(*height) - paper.y, style, *align)?;
            }
        }
    }
    Ok(())
}

fn draw_text(
    dc: &Dc,
    mut rect: RECT,
    text: &str,
    height: i32,
    style: &TextStyle,
    align: Align,
) -> Result<(), String> {
    // Split at UTF-8 boundaries before encoding. Measure and fit the whole
    // line together so the marker stays beside the number in narrow columns.
    let parts = match style {
        TextStyle::Marker { range, style } => [
            (&text[..range.start], None),
            (&text[range.clone()], Some(*style)),
            (&text[range.end..], None),
        ],
        _ => [(text, None), ("", None), ("", None)],
    };
    let parts = parts.map(|(s, marker)| (s.encode_utf16().collect::<Vec<_>>(), marker));
    let flags = DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_LEFT;
    let width = rect.right - rect.left;
    let available = rect.bottom - rect.top;
    let mut size = height.clamp(1, available);
    loop {
        let _base = Selected::font(dc, size, matches!(style, TextStyle::Bold), false)?;
        let mut offsets = [0; 3];
        let mut extent = SIZE::default();
        for ((text, marker), offset) in parts.iter().zip(&mut offsets) {
            if text.is_empty() {
                continue;
            }
            let _font = marker
                .map(|s| Selected::font(dc, size, s.bold, s.italic))
                .transpose()?;
            let count = i32::try_from(text.len()).map_err(|_| "Text is too long to print.")?;
            let mut part = SIZE::default();
            if unsafe { GetTextExtentPoint32W(dc.0, text.as_ptr(), count, &mut part) } == 0 {
                return Err("Windows could not measure the page text.".into());
            }
            *offset = extent.cx;
            extent.cx += part.cx;
            extent.cy = extent.cy.max(part.cy);
            if marker.is_some_and(|s| s.italic) && parts[2].0.is_empty() {
                // Allow for italic strokes extending past the last glyph's advance.
                extent.cx += (size + 5) / 6;
            }
        }
        if size > 1 && (extent.cx > width || extent.cy > available) {
            let fit = (width as f64 / extent.cx as f64).min(available as f64 / extent.cy as f64);
            size = ((size as f64 * fit) as i32).clamp(1, size - 1);
            continue;
        }
        let remaining = (width - extent.cx).max(0);
        let left = rect.left
            + match align {
                Align::Left => 0,
                Align::Center => remaining / 2,
                Align::Right => remaining,
            };
        for ((text, marker), offset) in parts.iter().zip(offsets) {
            if text.is_empty() {
                continue;
            }
            let _font = marker
                .map(|s| Selected::font(dc, size, s.bold, s.italic))
                .transpose()?;
            rect.left = left + offset;
            if unsafe { DrawTextW(dc.0, text.as_ptr(), text.len() as i32, &mut rect, flags) } == 0 {
                return Err("Windows could not draw the page text.".into());
            }
        }
        return Ok(());
    }
}
