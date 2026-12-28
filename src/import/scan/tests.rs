use super::*;
mod files;
mod forms;
mod guided;
mod recovery;
use crate::{
    import::{Choice, Issue},
    sample,
    storage::Storage,
};
use image::Luma;
use std::path::Path;

pub(crate) fn page(image: &GrayImage) -> Page {
    Page::new(image).unwrap()
}

fn white(w: u32, h: u32) -> GrayImage {
    GrayImage::from_pixel(w, h, Luma([255]))
}

fn fill(image: &mut GrayImage, x: u32, y: u32, w: u32, h: u32) {
    for i in x..x + w {
        for j in y..y + h {
            image.put_pixel(i, j, Luma([0]));
        }
    }
}

fn table() -> GrayImage {
    let mut image = white(640, 400);
    for x in [30, 260, 355, 460, 590] {
        fill(&mut image, x, 40, 2, 322);
    }
    for row in 0..=8 {
        fill(&mut image, 30, 40 + 40 * row, 562, 2);
    }
    fill(&mut image, 514, 87, 5, 28);
    image
}

fn headers(last: &str, other: &str) -> Vec<native::Word> {
    [(280., "Size"), (380., other), (490., last)]
        .map(|(x, title)| native::Word {
            text: title.into(),
            left: x,
            top: 28.,
            width: 40.,
            height: 21.,
        })
        .into()
}

#[test]
fn follows_order_in_both_positions_and_in_rotated_continuations() {
    let image = imageops::rotate90(&table());
    let first = grid::locate(image.clone(), None, |_| Ok(headers("ORDER", "Need"))).unwrap();
    assert_eq!(first.cells.len(), 7);
    let a = first.cells[0].order;
    assert!(a.x.abs_diff(460) <= 3);
    assert_eq!(
        digits::read(&a.crop(&first.image, 4, 3)),
        Reading::Estimate(1)
    );
    let continued = grid::locate(image.clone(), Some(&first.layout), |_| Ok(vec![])).unwrap();
    assert!(continued.continued);
    assert_eq!(continued.cells.len(), 8);
    assert_eq!(continued.cells[1].order, a);
    let reversed =
        grid::locate(image, Some(&first.layout), |_| Ok(headers("Need", "Order"))).unwrap();
    assert!(!reversed.continued);
    let b = reversed.cells[0].order;
    assert!(b.x.abs_diff(355) <= 3);
    assert_eq!(digits::read(&b.crop(&reversed.image, 4, 3)), Reading::Empty);
}

#[test]
fn unclear_missing_or_changed_headings_never_fall_back_to_need() {
    assert!(grid::locate(table(), None, |_| Ok(headers("O?der", "Need"))).is_err());
    let first = grid::locate(table(), None, |_| Ok(headers("Order", "Need"))).unwrap();
    assert!(grid::locate(table(), Some(&first.layout), |_| Ok(headers("", "Need"))).is_err());
    let mut changed = table();
    fill(&mut changed, 90, 40, 2, 322);
    assert!(grid::locate(changed, Some(&first.layout), |_| Ok(vec![])).is_err());
    assert!(
        grid::locate(white(640, 400), None, |_| panic!(
            "No OCR needed on a blank page"
        ))
        .is_err()
    );
}

#[test]
fn empty_dash_noise_clear_and_overwritten_digits_are_distinct() {
    let mut image = white(90, 38);
    fill(&mut image, 0, 0, 90, 2);
    fill(&mut image, 12, 25, 2, 2);
    assert_eq!(digits::read(&image), Reading::Empty);
    fill(&mut image, 15, 15, 52, 5);
    assert_eq!(digits::read(&image), Reading::Empty);
    fill(&mut image, 10, 3, 56, 33);
    assert_eq!(digits::read(&image), Reading::Unclear);
    let mut ones = white(90, 38);
    fill(&mut ones, 18, 4, 5, 30);
    assert_eq!(digits::read(&ones), Reading::Estimate(1));
    fill(&mut ones, 43, 4, 5, 30);
    assert_eq!(digits::read(&ones), Reading::Estimate(11));
}

#[test]
fn a_handwritten_two_can_loop_back_over_its_base() {
    let mut image = white(80, 38);
    for (y, row) in [
        "       ######",
        "     ###    ##",
        "    ##       ##",
        "   ##        ##",
        "            ##",
        "           ##",
        "          ##",
        "         ##",
        "        ##",
        "  ########",
        " ##    ####",
        "##    ##  ##",
        "##   ##    ##",
        "######      ##",
        " ###         ##",
        "              ##",
    ]
    .iter()
    .enumerate()
    {
        for (x, _) in row.match_indices('#') {
            fill(&mut image, 20 + 2 * x as u32, 3 + 2 * y as u32, 2, 2);
        }
    }
    assert_eq!(digits::read(&image), Reading::Estimate(2));
}

#[test]
fn slanted_digits_with_no_clear_vertical_gap_can_still_be_separate() {
    for reversed in [false, true] {
        let mut image = white(90, 40);
        for y in 0..34 {
            let shift = if reversed { y } else { 33 - y };
            for x in [16, 32] {
                fill(&mut image, x + shift * 3 / 5, y + 3, 5, 1);
            }
        }
        assert_eq!(digits::read(&image), Reading::Estimate(11));
    }
}

#[test]
fn a_conflicting_dark_reading_requires_review_but_faint_ink_alone_is_valid() {
    let mut image = white(90, 38);
    for y in 4..34 {
        for x in 0..5 {
            image.put_pixel(18 + x, y, Luma([150]));
            image.put_pixel(43 + x, y, Luma([150]));
        }
    }
    assert_eq!(digits::read(&image), Reading::Estimate(11));
    fill(&mut image, 18, 4, 5, 30);
    assert_eq!(digits::read(&image), Reading::Unclear);
}

pub(crate) fn scanned_order() -> ParsedOrder {
    let source = Source {
        page: 0,
        product: Area {
            x: 30,
            y: 80,
            w: 230,
            h: 40,
        },
        order: Area {
            x: 460,
            y: 80,
            w: 130,
            h: 40,
        },
        special: Some(Area {
            x: 355,
            y: 80,
            w: 105,
            h: 40,
        }),
        empty: false,
        check_special: true,
    };
    ParsedOrder {
        pages: vec![page(&table())],
        lines: vec![
            Line {
                name: "Rye loaf".into(),
                scan: Some(source.clone()),
                ..Default::default()
            },
            Line {
                name: "Oat loaf".into(),
                scan: Some(Source {
                    empty: true,
                    check_special: false,
                    ..source
                }),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

#[test]
fn rereading_skips_blanks_exact_names_and_cancelled_imports() {
    let mut order = scanned_order();
    let names = crate::import::ProductNames::from([("rye loaf".into(), Some(7))]);
    order.lines[0].name = "RYE   Loaf".into();
    // Decoding this page would fail if either cell reached the OCR step.
    order.pages[0].jpeg = "damaged".into();
    let before = order.clone();
    retry_names(&mut order, &names, || false).unwrap();
    retry_names(&mut order, &Default::default(), || true).unwrap();
    assert_eq!(order, before);
}

#[test]
fn unclear_scan_requires_quantity_special_and_overall_checks_after_reopen() {
    let mut storage = Storage::open(Path::new(":memory:")).unwrap();
    let mut data = sample::workspace();
    data.orders.clear();
    data.imports
        .queue("test.png".into(), scanned_order())
        .unwrap();
    data.imports.pending[0].set_store(Some(1));
    storage.save(&data).unwrap();
    let mut data = storage.load().unwrap().unwrap();
    let draft = &data.imports.pending[0];
    assert_eq!(draft.pages[0].decode().unwrap().dimensions(), (640, 400));
    assert_eq!(draft.review(&data).issues, [Some(Issue::Quantity), None]);
    assert_eq!(draft.rows[1].choice, Choice::Skip);
    data.imports.pending[0].rows[0].quantity = "7".into();
    assert_eq!(
        data.imports.pending[0].review(&data).issues[0],
        Some(Issue::Special)
    );
    let row = &mut data.imports.pending[0].rows[0];
    row.special = true;
    row.special_verified = true;
    assert!(data.apply_import(0, false).is_err());
    let draft = &mut data.imports.pending[0];
    draft.checked = true;
    draft.rows[1].choice = Choice::Auto;
    assert!(data.apply_import(0, false).is_err());
    data.imports.pending[0].rows[1].quantity = "3".into();
    data.apply_import(0, false).unwrap();
    assert_eq!(data.totals(7), (0, 7));
    assert_eq!(data.totals(15), (3, 0));
}

#[test]
fn invalid_page_references_and_oversized_crops_cannot_be_saved() {
    let mut data = sample::workspace();
    data.imports
        .queue("test.png".into(), scanned_order())
        .unwrap();
    data.imports.pending[0].rows[0]
        .source
        .scan
        .as_mut()
        .unwrap()
        .order
        .x = u32::MAX;
    assert!(data.validate().is_err());
    data.imports.pending[0].pages.clear();
    assert!(data.validate().is_err());
}

#[test]
fn a_new_global_rule_requires_rechecking_affected_scans_only() {
    use crate::import::{Match, Scope};
    let mut data = sample::workspace();
    data.orders.clear();
    data.imports
        .queue(
            "other.txt".into(),
            email::parse_text("2 x Rye loaf").unwrap(),
        )
        .unwrap();
    let other = &mut data.imports.pending[0];
    other.set_store(Some(1));
    other.rows[0].choice = Choice::Product(8);
    other.rows[0].scope = Some(Scope::All);
    for (file, name, store) in [
        ("first.pdf", "Rye loaf", 2),
        ("second.pdf", "Fruit loaf", 3),
    ] {
        let mut order = scanned_order();
        order.lines[0].name = name.into();
        data.imports.queue(file.into(), order).unwrap();
        let draft = data.imports.pending.last_mut().unwrap();
        draft.set_store(Some(store));
        draft.checked = true;
    }
    data.apply_import(0, false).unwrap();
    assert!(!data.imports.pending[0].checked);
    assert_eq!(
        data.imports.pending[0].review(&data).matches[0],
        Match::Saved(8)
    );
    assert!(data.imports.pending[1].checked);
}

#[test]
fn a_damaged_scan_blocks_restore_and_application_even_when_the_database_is_readable() {
    let mut data = sample::workspace();
    let mut order = scanned_order();
    order.pages[0].jpeg = "not a jpeg".into();
    data.imports.queue("bad-page.pdf".into(), order).unwrap();
    let draft = &mut data.imports.pending[0];
    draft.set_store(Some(1));
    draft.rows[0].quantity = "8".into();
    draft.rows[0].special_verified = true;
    draft.checked = true;
    let before = data.clone();
    assert!(data.apply_import(0, true).unwrap_err().contains("page 1"));
    assert_eq!(data, before);
    std::fs::create_dir_all("target").unwrap();
    let path = Path::new("target").join(format!("test-scan-{}.db", std::process::id()));
    assert!(!path.exists());
    let mut storage = Storage::open(&path).unwrap();
    storage.save(&data).unwrap();
    assert!(Storage::read_backup(&path).unwrap_err().contains("page 1"));
    storage
        .save_archived(&sample::workspace(), "Replace")
        .unwrap();
    assert!(storage.archived_order(1).unwrap_err().contains("page 1"));
    drop(storage);
    std::fs::remove_file(path).unwrap();
}
