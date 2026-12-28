use super::*;

fn reading(grid: &grid::Grid, row: usize) -> Reading {
    digits::read(&grid.cells[row].order.crop(&grid.image, 4, 3))
}

#[test]
fn a_broken_rule_and_stray_line_do_not_hide_the_heading_or_shift_the_order() {
    let mut image = table();
    for x in 30..592 {
        for y in 80..82 {
            image.put_pixel(x, y, Luma([255]));
        }
    }
    fill(&mut image, 30, 180, 562, 1);
    fill(&mut image, 514, 327, 5, 28);
    let grid = grid::locate(image, None, |_| Ok(headers("Order", "Need"))).unwrap();
    assert_eq!(grid.cells.len(), 7);
    assert!(grid.estimated_rows);
    assert_eq!(reading(&grid, 0), Reading::Estimate(1));
    assert_eq!(reading(&grid, 6), Reading::Estimate(1));
    assert!((1..6).all(|i| reading(&grid, i) == Reading::Empty));
}

#[test]
fn a_long_gap_cannot_silently_truncate_a_table() {
    let first = grid::locate(table(), None, |_| Ok(headers("Order", "Need"))).unwrap();
    for missing in [[120, 160], [240, 280]] {
        let mut page = table();
        for y in missing {
            imageops::replace(&mut page, &white(562, 2), 30, y);
        }
        let result = grid::locate(page, Some(&first.layout), |_| Ok(vec![]));
        assert!(result.is_err());
    }
}

#[test]
fn a_taller_header_is_read_without_losing_the_first_product() {
    let mut page = table();
    imageops::replace(&mut page, &white(562, 2), 30, 40);
    fill(&mut page, 30, 20, 562, 2);
    for x in [30, 260, 355, 460, 590] {
        fill(&mut page, x, 20, 2, 22);
    }
    // The only heading text is above the evenly spaced part of the grid.
    fill(&mut page, 490, 32, 8, 14);
    let grid = grid::locate(page, None, |band| {
        let heading = band.width() == 640
            && (0..band.height())
                .filter(|&y| band.get_pixel(494, y)[0] < 100)
                .count()
                > 10;
        Ok(if heading {
            headers("Order", "Need")
        } else {
            vec![]
        })
    })
    .unwrap();
    assert!(!grid.continued);
    assert_eq!(grid.cells.len(), 7);
    assert_eq!(grid.cells[0].row, 1);
    assert_eq!(reading(&grid, 0), Reading::Estimate(1));
    assert_eq!(reading(&grid, 1), Reading::Empty);
}

#[test]
fn faded_ink_and_a_shadow_on_a_short_table_keep_empty_cells_empty() {
    let original = table();
    for faded in [true, false] {
        let mut image = white(640, 1200);
        for (x, y, p) in original.enumerate_pixels() {
            let paper = if faded { 244 } else { 120 + x / 5 };
            let ink = if faded { 162 } else { 30 };
            let value = if p[0] == 0 { ink } else { paper };
            image.put_pixel(x, y + 90, Luma([value as u8]));
        }
        let grid = grid::locate(image, None, |_| Ok(headers("Order", "Need"))).unwrap();
        assert_eq!(grid.cells.len(), 7);
        assert_eq!(reading(&grid, 0), Reading::Estimate(1));
        assert!((1..7).all(|i| reading(&grid, i) == Reading::Empty));
    }
}

#[test]
fn wide_margins_and_repeated_pen_strokes_are_not_extra_columns() {
    let mut image = white(1400, 480);
    imageops::replace(&mut image, &table(), 0, 0);
    // A stack of aligned marks can resemble a divider in the top few rows.
    for y in [122, 162, 202] {
        fill(&mut image, 514, y, 5, 37);
    }
    let grid = grid::locate(image, None, |_| Ok(headers("Order", "Need"))).unwrap();
    assert_eq!(grid.cells.len(), 7);
    for i in 0..4 {
        assert_eq!(reading(&grid, i), Reading::Estimate(1));
        assert!(grid.cells[i].order.w.abs_diff(130) <= 2);
    }
    assert!((4..7).all(|i| reading(&grid, i) == Reading::Empty));
}

#[test]
fn a_stroke_near_the_rule_is_not_part_of_the_border() {
    let mut image = table();
    fill(&mut image, 478, 121, 5, 39);
    let grid = grid::locate(image, None, |_| Ok(headers("Order", "Need"))).unwrap();
    assert!(grid.cells[1].order.x.abs_diff(460) <= 2);
    assert_eq!(reading(&grid, 1), Reading::Estimate(1));
}

#[test]
fn a_shifted_resized_continuation_can_turn_but_must_keep_every_column() {
    let first = grid::locate(table(), None, |_| Ok(headers("Order", "Need"))).unwrap();
    let mut page = white(780, 460);
    let resized = imageops::resize(&table(), 672, 420, imageops::FilterType::Triangle);
    imageops::replace(&mut page, &resized, 75, 15);
    let locate = |image: &GrayImage| {
        grid::locate(imageops::rotate90(image), Some(&first.layout), |_| {
            Ok(vec![])
        })
    };
    let next = locate(&page).unwrap();
    assert!(next.continued);
    assert_eq!(next.cells.len(), 8);
    assert!(next.cells[1].order.x.abs_diff(558) <= 2);
    assert_eq!(reading(&next, 1), Reading::Estimate(1));
    // Move just the Need/Order divider. The column count still matches.
    imageops::replace(&mut page, &white(6, 350), 556, 50);
    fill(&mut page, 526, 57, 2, 338);
    assert!(locate(&page).is_err());
}

#[test]
fn a_second_reading_can_fill_a_gap_but_cannot_override_need() {
    let image = table();
    let x = [30, 260, 355, 460, 590];
    let read = |first: &str| {
        let mut pass = 0;
        headings::identify(&image, &x, 40, 40, None, &mut |sheet| {
            pass += 1;
            if pass == 1 {
                return Ok(headers(first, ""));
            }
            // Read a split word from the last isolated cell, out of order.
            let center = sheet.width() as f32 * 7. / 8.;
            Ok([(center, "der"), (center - 24., "Or")]
                .map(|(left, text)| native::Word {
                    text: text.into(),
                    left,
                    top: 24.,
                    width: 22.,
                    height: 24.,
                })
                .into())
        })
        .unwrap()
    };
    let headings::Header::Found(columns) = read("") else {
        panic!("Expected the isolated Order heading");
    };
    assert_eq!(columns[0].order, 3);
    assert!(matches!(read("Need"), headings::Header::Unclear));
    assert!(matches!(read("Ned"), headings::Header::Unclear));
    assert!(matches!(read("Ordr"), headings::Header::Found(_)));
}

#[test]
fn identical_widths_cannot_identify_an_upside_down_continuation() {
    let mut page = white(640, 400);
    for x in [60, 190, 320, 450, 580] {
        fill(&mut page, x, 40, 2, 322);
    }
    for row in 0..=8 {
        fill(&mut page, 60, 40 + 40 * row, 522, 2);
    }
    let first = grid::locate(page.clone(), None, |_| Ok(headers("Order", "Need"))).unwrap();
    let next = imageops::rotate180(&page);
    assert!(grid::locate(next, Some(&first.layout), |_| Ok(vec![])).is_err());
}

#[test]
fn a_damaged_heading_or_ocr_error_cannot_become_a_continuation() {
    let first = grid::locate(table(), None, |_| Ok(headers("Order", "Need"))).unwrap();
    let broken = grid::locate(table(), Some(&first.layout), |_| {
        Ok(headers("O?der", "").into_iter().skip(2).collect())
    });
    assert!(broken.is_err());
    let mut passes = 0;
    let failed = grid::locate(table(), Some(&first.layout), |_| {
        passes += 1;
        if passes == 1 {
            Ok(Vec::new())
        } else {
            Err("OCR failed".into())
        }
    });
    assert_eq!(failed.err().as_deref(), Some("OCR failed"));
}

#[test]
fn a_missing_divider_cannot_turn_need_and_order_into_one_quantity() {
    let result = headings::identify(&table(), &[30, 260, 355, 590], 40, 40, None, &mut |sheet| {
        if sheet.width() == 640 {
            Ok(headers("Order", "Need"))
        } else {
            Ok(vec![native::Word {
                text: "Order".into(),
                left: 775.,
                top: 24.,
                width: 50.,
                height: 24.,
            }])
        }
    });
    assert!(matches!(result, Ok(headings::Header::Unclear)));
}

#[test]
fn an_unreadable_second_block_cannot_disappear_from_a_repeated_form() {
    let mut page = white(1200, 400);
    let original = table();
    imageops::replace(&mut page, &original, 0, 0);
    let repeated = imageops::crop_imm(&original, 30, 0, 562, 400);
    imageops::replace(&mut page, &*repeated, 590, 0);
    let first = grid::locate(page.clone(), None, |_| {
        let mut words = headers("Order", "Need");
        let mut other = headers("Order", "Need");
        for word in &mut other {
            word.left += 560.;
        }
        words.extend(other);
        Ok(words)
    })
    .unwrap();
    assert_eq!(first.cells.len(), 14);
    let result = grid::locate(page, Some(&first.layout), |sheet| {
        Ok(if sheet.width() == 1200 {
            headers("Order", "Need")
        } else {
            vec![]
        })
    });
    assert!(result.is_err());
}
