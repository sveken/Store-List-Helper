use super::*;
use crate::report::{Align, Command, TextStyle};

fn preview_fixture() -> Page {
    let header = Rect {
        x: 100,
        y: 100,
        w: 1900,
        h: 150,
    };
    Page {
        commands: vec![
            Command::Fill {
                rect: header,
                rgb: [230; 3],
            },
            Command::Text {
                rect: header,
                text: "Sample & test".into(),
                height: 70,
                style: TextStyle::Bold,
                align: Align::Center,
                gray: 0,
            },
            Command::Fill {
                rect: Rect {
                    y: 250,
                    h: 1,
                    ..header
                },
                rgb: [0; 3],
            },
            Command::Text {
                rect: Rect { y: 2600, ..header },
                text: "12".to_owned(),
                height: 55,
                style: TextStyle::Regular,
                align: Align::Right,
                gray: 20,
            },
        ],
    }
}

#[test]
fn preview_is_opaque_and_places_text_and_rules_on_the_page() {
    let rgba = preview(&preview_fixture(), 420).unwrap();
    assert_eq!(rgba.len(), 420 * 594 * 4);
    assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    let pixel = |x: usize, y: usize| rgba[(420 * y + x) * 4];
    assert_eq!(pixel(0, 0), 255);
    assert_eq!(pixel(20, 20), 230);
    assert_eq!(pixel(20, 50), 0); // sub-pixel rule remains visible
    assert_eq!(pixel(20, 51), 255);
    assert!((25..45).any(|y| (175..245).any(|x| pixel(x, y) < 100)));
    assert!((520..550).any(|y| (385..400).any(|x| pixel(x, y) < 100)));
}

#[test]
fn alternating_rows_line_up_across_split_packing_lists() {
    use crate::report::{PrintOptions, ProductColumns};

    let data = crate::sample::workspace();
    let mut options = PrintOptions::default();
    options.layouts.get_mut(1).columns = ProductColumns::Two;
    let pages = data.list(1).unwrap().pages(&data, &options);
    let page = &pages[0];
    let rgba = preview(page, 1050).unwrap();
    let shade = |label: &str| {
        let rect = page
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                Command::Text { text, rect, .. } if text == label => Some(rect),
                _ => None,
            })
            .unwrap();
        // Sample the padding between the product label and the first store.
        let x = (rect.x + rect.w + 2) as usize / 2;
        let y = (rect.y + rect.h / 2) as usize / 2;
        rgba[(y * 1050 + x) * 4]
    };
    let stripe = shade("Wholemeal loaf");
    assert!(shade("Product") < stripe && stripe <= 235);
    assert_eq!(shade("Country sourdough"), 255);
    assert_eq!(shade("Seeded loaf"), 255);
    assert_eq!(shade("Ciabatta"), 255);
    assert_eq!(shade("Brioche rolls · 4 pack"), stripe);
}

#[test]
fn only_enabled_special_cells_get_yellow_across_the_quantity_and_marker() {
    for (data, enabled) in [
        (crate::sample::workspace(), false),
        (crate::sample::highlighted_workspace(), true),
    ] {
        let pages = data.list(1).unwrap().pages(&data, &Default::default());
        let page = &pages[0];
        let rgba = preview(page, 1050).unwrap();
        for command in &page.commands {
            let Command::Text { text, rect, .. } = command else {
                continue;
            };
            // Read both sides of the cell above the glyphs. Includes specials
            // on white and striped rows, regular quantities and the page key.
            for x in [rect.x + 6, rect.x + rect.w - 6] {
                let pixel = ((rect.y + 6) as usize / 2 * 1050 + x as usize / 2) * 4;
                let yellow = rgba[pixel..pixel + 3] == [255, 239, 102];
                assert_eq!(yellow, enabled && text.ends_with(" SP"), "{text}");
            }
        }
    }
}

#[test]
fn invalid_page_requests_fail_before_allocating_or_opening_a_dialog() {
    assert!(preview(&preview_fixture(), 0).is_err());
    assert!(preview(&preview_fixture(), usize::MAX).is_err());
    assert!(print(0, &[]).is_err());
    let cancel = std::sync::atomic::AtomicBool::new(true);
    assert!(render_pdf(&[], &cancel).is_err());
    assert!(render_pdf(&[preview_fixture()], &cancel).unwrap().is_none());
}

#[test]
fn normal_margins_preserve_actual_size_and_large_margins_keep_content_visible() {
    let normal = Rect {
        x: 45,
        y: 50,
        w: 2000,
        h: 2860,
    };
    let page = fit_page(WIDTH, HEIGHT, normal).unwrap();
    assert_eq!((page.x, page.y, page.w, page.h), (-45, -50, WIDTH, HEIGHT));

    let narrow = Rect {
        x: 130,
        y: 25,
        w: 1800,
        h: 2750,
    };
    let page = fit_page(WIDTH, HEIGHT, narrow).unwrap();
    assert!(page.w < WIDTH);
    assert!((page.w * HEIGHT - page.h * WIDTH).abs() < HEIGHT);
    let inset = (page.w * MARGIN + WIDTH / 2) / WIDTH;
    assert!(page.x + inset >= 0);
    assert!(page.x + page.w - inset <= narrow.w);
    assert!(fit_page(WIDTH, HEIGHT, Rect { h: 0, ..normal }).is_err());
}

#[test]
fn driver_cancellation_is_distinct_from_a_failed_job() {
    assert_eq!(step("start", || 42), Ok(Some(42)));
    assert_eq!(step("start", || SP_USERABORT), Ok(None));
    assert_eq!(
        step("start", || {
            unsafe { SetLastError(ERROR_CANCELLED) };
            SP_ERROR
        }),
        Ok(None)
    );
    assert!(step("start", || SP_ERROR).is_err());
}

#[test]
#[ignore = "Submits the three sample reports to Microsoft Print to PDF only"]
fn microsoft_print_to_pdf() {
    use std::{fs, path::Path, sync::atomic::AtomicBool};

    let data = crate::sample::highlighted_workspace();
    let pages: Vec<_> = data
        .lists
        .iter()
        .flat_map(|list| list.pages(&data, &Default::default()))
        .collect();
    assert_eq!(pages.len(), 3);
    let bytes = render_pdf(&pages, &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    let pdf = pdf_extract::Document::load_mem(&bytes).unwrap();
    assert_eq!(pdf.get_pages().len(), 3);
    assert!(!pdf.trailer.has(b"Info"));
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&target).unwrap();
    let path = target.join(format!("print-check-{}.pdf", std::process::id()));
    assert!(!path.exists(), "Refusing to overwrite an existing PDF");
    fs::write(&path, &bytes).unwrap();
    println!("Generated {}", path.display());
}
