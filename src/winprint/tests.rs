use super::*;
use crate::report::{Align, Command};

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
                gray: 230,
            },
            Command::Text {
                rect: header,
                text: "Sample & test".into(),
                height: 70,
                bold: true,
                align: Align::Center,
                gray: 0,
            },
            Command::Fill {
                rect: Rect {
                    y: 250,
                    h: 1,
                    ..header
                },
                gray: 0,
            },
            Command::Text {
                rect: Rect { y: 2600, ..header },
                text: "12".to_owned(),
                height: 55,
                bold: false,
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
fn invalid_page_requests_fail_before_allocating_or_opening_a_dialog() {
    assert!(preview(&preview_fixture(), 0).is_err());
    assert!(preview(&preview_fixture(), usize::MAX).is_err());
    assert!(print(0, &[]).is_err());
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
    assert_eq!(step("start", || SP_USERABORT), Ok(false));
    assert_eq!(
        step("start", || {
            unsafe { SetLastError(ERROR_CANCELLED) };
            SP_ERROR
        }),
        Ok(false)
    );
    assert!(step("start", || SP_ERROR).is_err());
}

#[test]
#[ignore = "Submits the three sample reports to Microsoft Print to PDF only"]
fn microsoft_print_to_pdf() {
    use std::{
        fs,
        os::windows::ffi::OsStrExt,
        path::Path,
        thread,
        time::{Duration, Instant},
    };

    let data = crate::sample::workspace();
    let mut pages = Vec::new();
    for report in &data.lists {
        let sample = report.pages(&data, &Default::default());
        assert!(!sample.is_empty(), "Missing {} sample report", report.name);
        pages.extend(sample);
    }
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&target).unwrap();
    let path = target.join(format!("print-check-{}.pdf", std::process::id()));
    assert!(!path.exists(), "Refusing to overwrite an existing PDF");
    let output: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        dmSpecVersion: DM_SPECVERSION as u16,
        ..Default::default()
    };
    set_a4(&mut mode);
    let dc = Dc(unsafe { CreateDCW(w!("WINSPOOL"), w!("Microsoft Print to PDF"), null(), &mode) });
    assert!(!dc.0.is_null(), "Microsoft Print to PDF is unavailable");
    assert!(submit(&dc, &pages, output.as_ptr()).unwrap());
    drop(dc);
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Ok(pdf) = fs::read(&path)
            && pdf.starts_with(b"%PDF-")
            && pdf.trim_ascii_end().ends_with(b"%%EOF")
        {
            println!("Generated {}", path.display());
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("The PDF did not finish writing within 15 seconds.");
}
