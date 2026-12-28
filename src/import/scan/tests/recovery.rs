use super::*;
use std::cell::Cell;

#[test]
fn unverified_order_headings_keep_the_original_page_without_guessing() {
    let mut faded = table();
    for pixel in faded.pixels_mut() {
        pixel[0] = pixel[0].min(180);
    }
    let result = scan(
        1,
        |_| Ok(faded.clone()),
        &mut |_, _| Ok(()),
        Ok(|_: &GrayImage| Ok(headers("O?der", "Need"))),
    )
    .unwrap();
    result.validate().unwrap();
    assert!(result.lines.is_empty());
    let page = &result.pages[0];
    assert!(page.manual_reason.as_ref().unwrap().contains("Order"));
    let saved = page.decode().unwrap();
    assert_eq!(saved.dimensions(), faded.dimensions());
    // The contrast adjustment used for recognition would turn this white.
    assert!(saved.get_pixel(0, 0)[0].abs_diff(180) <= 3);
    assert!(saved.get_pixel(516, 102)[0] < 60);
}

#[test]
fn a_failed_page_keeps_neighbouring_rows_but_breaks_the_continuation() {
    let current = Cell::new(0);
    let result = scan(
        5,
        |page| {
            current.set(page);
            Ok(if page == 3 { white(640, 400) } else { table() })
        },
        &mut |_, _| Ok(()),
        Ok(|sheet: &GrayImage| {
            if sheet.width() != 640 {
                return Ok(Vec::new());
            }
            match current.get() {
                0 | 2 => Ok(headers("Order", "Need")),
                1 => Ok(headers("Unknown", "Need")),
                4 => Ok(Vec::new()), // Same grid, no headings after the gap.
                _ => panic!("A blank page has no headings"),
            }
        }),
    )
    .unwrap();
    result.validate().unwrap();
    assert_eq!(result.pages.len(), 5);
    for (i, page) in result.pages.iter().enumerate() {
        assert_eq!(page.manual_reason.is_some(), !matches!(i, 0 | 2));
        assert_eq!(page.decode().unwrap().dimensions(), (640, 400));
    }
    assert_eq!(result.lines.len(), 14);
    for (rows, page) in result.lines.chunks(7).zip([0, 2]) {
        assert_eq!(rows[0].quantity, 1);
        assert!(
            rows.iter()
                .all(|line| line.scan.as_ref().unwrap().page == page)
        );
    }
}

#[test]
fn missing_ocr_keeps_every_page_but_cancellation_and_render_errors_stop_import() {
    let unavailable: Result<fn(&GrayImage) -> Words, _> = Err(OCR_UNAVAILABLE);
    let result = scan(2, |_| Ok(table()), &mut |_, _| Ok(()), unavailable).unwrap();
    result.validate().unwrap();
    assert!(result.lines.is_empty());
    assert_eq!(result.pages.len(), 2);
    for page in result.pages {
        assert_eq!(page.manual_reason.as_deref(), Some(OCR_UNAVAILABLE));
        assert_eq!(page.decode().unwrap().dimensions(), (640, 400));
    }

    let cancelled = scan(
        2,
        |_| Ok(table()),
        &mut |i, _| {
            if i == 2 {
                Err("cancelled".into())
            } else {
                Ok(())
            }
        },
        unavailable,
    );
    assert_eq!(cancelled.unwrap_err(), "cancelled");
    let broken = scan(
        2,
        |i| {
            if i == 1 {
                Err("damaged page".into())
            } else {
                Ok(table())
            }
        },
        &mut |_, _| Ok(()),
        unavailable,
    );
    assert_eq!(broken.unwrap_err(), "damaged page");
}

#[test]
fn failed_label_ocr_preserves_order_crops_and_requires_checking_specials() {
    let result = scan(
        1,
        |_| Ok(table()),
        &mut |_, _| Ok(()),
        Ok(|sheet: &GrayImage| {
            if sheet.width() == 640 {
                Ok(headers("Order", "Special"))
            } else {
                Err("labels unavailable".into())
            }
        }),
    )
    .unwrap();
    result.validate().unwrap();
    assert!(result.pages[0].manual_reason.is_none());
    assert_eq!(result.lines.len(), 7);
    assert_eq!(result.lines[0].quantity, 1);
    assert!(result.lines.iter().skip(1).all(Line::blank));
    for line in result.lines {
        let source = line.scan.unwrap();
        assert!(source.check_special && source.special.is_some());
        assert!(line.name.is_empty() && !line.special);
    }
    assert!(result.warnings.iter().any(|s| s.contains("labels")));
}

#[test]
fn small_images_allow_manual_review_but_invalid_or_oversized_files_still_fail() {
    for (w, h, format) in [(85, 63, ImageFormat::Png), (1, 8000, ImageFormat::Jpeg)] {
        let mut buffer = Cursor::new(Vec::new());
        white(w, h).write_to(&mut buffer, format).unwrap();
        let result = image(buffer.get_ref(), format == ImageFormat::Png).unwrap();
        result.validate().unwrap();
        assert!(result.lines.is_empty());
        assert!(result.pages[0].manual_reason.is_some());
        let saved = result.pages[0].decode().unwrap();
        assert_eq!(saved.dimensions(), (w, h.min(MAX_SIDE)));
    }
    let mut oversized = Cursor::new(Vec::new());
    white(1, 10_001)
        .write_to(&mut oversized, ImageFormat::Png)
        .unwrap();
    assert!(image(oversized.get_ref(), true).is_err());
    assert!(image(b"not a JPEG", false).is_err());
}

#[test]
fn manual_pages_cannot_have_automatic_cells_or_invalid_reasons() {
    let mut order = scanned_order();
    let page = serde_json::to_value(&order.pages[0]).unwrap();
    assert!(page.get("manual_reason").is_none());
    assert_eq!(
        serde_json::from_value::<Page>(page).unwrap(),
        order.pages[0]
    );
    order.pages[0].manual_reason = Some("No readable grid.".into());
    assert!(validate_pages(&order.pages));
    assert!(order.validate().is_err());
    for reason in ["  ".into(), "bad\nreason".into(), "é".repeat(257)] {
        order.pages[0].manual_reason = Some(reason);
        assert!(!validate_pages(&order.pages));
    }
}
