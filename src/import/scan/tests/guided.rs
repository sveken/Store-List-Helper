use super::{fill, page, table, white};
use crate::import::{
    Line,
    scan::{
        Area, Page,
        guided::{
            Block, Sheet, boundaries, prepare, read_columns, rescan, suggested_rows, validate,
        },
        validate_pages,
    },
};
use image::{GrayImage, imageops};

fn manual(image: &GrayImage) -> Page {
    let mut p = page(image);
    p.manual_reason = Some("Unreadable heading.".into());
    p
}

fn block(sheet: &Sheet, skip: usize) -> Block {
    let column = |i: usize| Area {
        x: sheet.x[i],
        y: sheet.y[skip],
        w: sheet.x[i + 1] - sheet.x[i],
        h: sheet.y.last().unwrap() - sheet.y[skip],
    };
    Block {
        product: column(0),
        order: column(3),
        special: None,
        rows: sheet.y.len() - 1 - skip,
    }
}

#[test]
fn rotation_and_missing_rules_keep_the_first_and_last_product_rows() {
    let mut image = table();
    for y in [40, 120, 160] {
        imageops::replace(&mut image, &white(562, 2), 30, y);
    }
    fill(&mut image, 30, 20, 562, 2);
    for x in [30, 260, 355, 460, 590] {
        fill(&mut image, x, 20, 2, 22);
    }
    fill(&mut image, 514, 327, 5, 28);
    let original = manual(&imageops::rotate90(&image));
    let sheet = prepare(&original, 3).unwrap();
    assert_eq!(sheet.image.dimensions(), (640, 400));
    assert_eq!(sheet.x.len(), 5);
    assert_eq!(sheet.y.len(), 9);
    for (&line, expected) in sheet
        .y
        .iter()
        .zip([20, 80, 120, 160, 200, 240, 280, 320, 360])
    {
        assert!(line.abs_diff(expected) <= 2);
    }
    let result = read_columns(&sheet, &[block(&sheet, 1)], |_| Ok(vec![]), || false).unwrap();
    result.validate().unwrap();
    assert_eq!(result.lines.len(), 7);
    assert_eq!(result.lines[0].quantity, 1);
    assert_eq!(result.lines[6].quantity, 1);
    assert!(result.lines[1..6].iter().all(Line::blank));
    let upright = result.pages[0].decode().unwrap();
    assert_eq!(upright.dimensions(), (640, 400));
    assert!(upright.get_pixel(516, 102)[0] < 60);
    assert!(result.pages[0].manual_reason.is_none() && !result.pages[0].guided);
    assert_eq!(original.decode().unwrap().dimensions(), (400, 640));
}

#[test]
fn selected_order_excludes_need_and_failed_label_ocr_keeps_the_crops() {
    let mut image = table();
    fill(&mut image, 394, 127, 5, 28); // Need only
    fill(&mut image, 495, 167, 60, 26); // a crossed-out quantity
    let sheet = prepare(&manual(&image), 0).unwrap();
    let mut selected = block(&sheet, 1);
    selected.special = Some(Area {
        x: sheet.x[1],
        w: sheet.x[2] - sheet.x[1],
        ..selected.product
    });
    let result = read_columns(&sheet, &[selected], |_| Err("No OCR".into()), || false).unwrap();
    assert_eq!(result.lines[0].quantity, 1);
    assert!(result.lines[1].blank());
    assert!(!result.lines[2].blank());
    assert_eq!(result.lines[2].quantity, 0);
    assert!(result.lines[3..].iter().all(Line::blank));
    assert!(result.warnings.iter().any(|w| w.contains("labels")));
    for line in result.lines {
        assert!(line.name.is_empty());
        let source = line.scan.unwrap();
        assert_eq!(source.page, 0);
        assert!(source.check_special && source.special.is_some());
        assert!(source.valid(&result.pages));
    }
}

#[test]
fn freehand_blocks_use_the_entered_count_even_without_grid_lines() {
    let mut image = white(640, 400);
    let sheet = prepare(&manual(&image), 0).unwrap();
    assert!(sheet.x.is_empty() && sheet.y.is_empty());
    let region = |x, w| Area {
        x,
        y: 80,
        w,
        h: 201,
    };
    let blocks = [
        Block {
            product: region(0, 180),
            order: region(190, 90),
            special: None,
            rows: 5,
        },
        Block {
            product: region(280, 260),
            order: region(540, 100),
            special: None,
            rows: 4,
        },
    ];
    let empty = read_columns(&sheet, &blocks, |_| Ok(vec![]), || false).unwrap_err();
    assert!(empty.contains("No marks"));
    assert_eq!(suggested_rows(&sheet, blocks[0].product), None);
    fill(&mut image, 227, 168, 5, 28);
    fill(&mut image, 603, 238, 5, 36);
    let sheet = prepare(&manual(&image), 0).unwrap();
    let order = read_columns(&sheet, &blocks, |_| Ok(vec![]), || false).unwrap();
    assert_eq!(order.lines.len(), 9);
    assert_eq!(order.lines.iter().filter(|l| !l.blank()).count(), 2);
    assert_eq!(order.lines[2].quantity, 1);
    assert_eq!(order.lines[8].quantity, 1);
    assert_eq!(order.lines[8].location, "Page 1 · block 2 · row 4");
    assert!(order.warnings.iter().any(|w| w.contains("Special")));
    for (chunk, block) in [
        (&order.lines[..5], &blocks[0]),
        (&order.lines[5..], &blocks[1]),
    ] {
        let mut next = block.order.y;
        for line in chunk {
            let crop = line.scan.as_ref().unwrap().order;
            assert_eq!(crop.y, next);
            next += crop.h;
        }
        assert_eq!(next, block.order.y + block.order.h);
    }
}

#[test]
fn tiny_marks_still_reach_review_without_inventing_a_quantity() {
    let mut image = white(160, 100);
    fill(&mut image, 117, 21, 1, 8);
    fill(&mut image, 117, 54, 2, 17);
    let original = manual(&image);
    let sheet = prepare(&original, 0).unwrap();
    let scale = sheet.image.width() / image.width();
    let group = |y, h, rows| {
        let area = |x, w| Area {
            x: x * scale,
            y: y * scale,
            w: w * scale,
            h: h * scale,
        };
        Block {
            product: area(5, 80),
            order: area(95, 45),
            special: None,
            rows,
        }
    };
    let groups = [group(10, 30, 3), group(50, 50, 2)];
    let result = read_columns(&sheet, &groups, |_| Ok(vec![]), || false).unwrap();
    assert_eq!(result.lines.len(), 5);
    assert!(result.lines[0].blank() && result.lines[2].blank() && result.lines[4].blank());
    assert!(!result.lines[1].blank());
    assert_eq!(result.lines[1].quantity, 0);
    assert_eq!(result.lines[3].quantity, 1);
    assert!(result.warnings.iter().any(|w| w.contains("too small")));
    assert_eq!(original.decode().unwrap().dimensions(), (160, 100));
    result.validate().unwrap();
}

#[test]
fn drawing_just_past_the_rulings_does_not_add_two_partial_rows() {
    let sheet = prepare(&manual(&table()), 0).unwrap();
    let mut selected = block(&sheet, 1);
    for area in [&mut selected.product, &mut selected.order] {
        area.y -= 4;
        area.h += 9;
    }
    assert_eq!(suggested_rows(&sheet, selected.product), Some(7));
    let edges = boundaries(&sheet, &selected);
    assert_eq!(edges[0], selected.product.y);
    assert_eq!(&edges[1..7], &sheet.y[2..8]);
    assert_eq!(edges[7], selected.product.y + selected.product.h);
    selected.rows = 6;
    assert_eq!(boundaries(&sheet, &selected).len(), 7);
    selected.product.y += 24;
    assert_eq!(suggested_rows(&sheet, selected.product), None);
}

#[test]
fn invalid_selections_and_cancellation_do_not_read_or_create_partial_rows() {
    let sheet = prepare(&manual(&table()), 0).unwrap();
    let valid = block(&sheet, 1);
    assert!(validate(&sheet, &[]).is_err());
    assert!(validate(&sheet, &[valid.clone(), valid.clone()]).is_err());
    for rows in [0, 20, usize::MAX] {
        let invalid = Block {
            rows,
            ..valid.clone()
        };
        assert!(validate(&sheet, &[invalid]).is_err());
    }
    for order in [
        valid.product,
        Area {
            x: u32::MAX,
            ..valid.order
        },
        Area {
            w: u32::MAX,
            ..valid.order
        },
        Area {
            w: 12,
            ..valid.order
        },
        Area {
            y: 0,
            ..valid.order
        },
    ] {
        let invalid = Block {
            order,
            ..valid.clone()
        };
        assert!(
            read_columns(
                &sheet,
                &[invalid],
                |_| panic!("invalid selection"),
                || false
            )
            .is_err()
        );
    }
    let blocks = [valid];
    assert!(
        rescan(&sheet, &blocks, &Default::default(), || true)
            .unwrap_err()
            .contains("cancelled")
    );
    let cancelled = std::cell::Cell::new(false);
    let result = read_columns(
        &sheet,
        &blocks,
        |_| {
            cancelled.set(true);
            Ok(vec![])
        },
        || cancelled.get(),
    );
    assert!(result.unwrap_err().contains("cancelled"));
}

#[test]
fn a_guided_page_cannot_also_be_pending_manual_entry() {
    let mut p = manual(&table());
    let saved = serde_json::to_value(&p).unwrap();
    assert!(saved.get("guided").is_none());
    assert_eq!(serde_json::from_value::<Page>(saved).unwrap(), p);
    p.guided = true;
    assert!(!validate_pages(std::slice::from_ref(&p)));
    p.manual_reason = None;
    assert!(validate_pages(std::slice::from_ref(&p)));
    let saved = serde_json::to_value(&p).unwrap();
    assert_eq!(serde_json::from_value::<Page>(saved).unwrap(), p);
}
