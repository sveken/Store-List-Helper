use super::*;

fn preview() -> ParsedOrder {
    let mut scan = scan::tests::scanned_order();
    scan.lines[0].location = "Page 1 · block 2 · row 8".into();
    scan.lines[0].name = "Small rolls".into();
    scan.lines[0].quantity = 5;
    scan.lines[1].location = "Page 1 · block 2 · row 9".into();
    scan
}

#[test]
fn accepting_one_page_keeps_edits_other_reviews_and_manual_rows_after_reopening() {
    let mut order = mixed_order();
    let mut next = scan::tests::scanned_order();
    for line in &mut next.lines {
        line.scan.as_mut().unwrap().page = 2;
    }
    order.pages.extend(next.pages);
    order.lines.extend(next.lines);
    order.pages.extend(manual_order().pages);
    order.pages.extend(manual_order().pages);
    order.warnings.push("Check quantities.".into());
    let mut data = queued(order.clone());
    queue(&mut data, "2 x Small rolls").unwrap();
    let draft = &mut data.imports.pending[0];
    draft.rows[0].quantity = "7".into();
    draft.rows[0].special_verified = true;
    draft.rows[2].choice = Choice::Product(2);
    draft.rows[2].scope = Some(Scope::Store);
    for page in [1, 4] {
        draft
            .set_manual_item(page, &data.products[0], "3".into(), Some(true))
            .unwrap();
    }
    draft.finish_manual_page(1).unwrap();
    draft.finish_manual_page(3).unwrap();
    draft.checked = true;
    let before = data.imports.pending.clone();

    let mut scan = preview();
    scan.pages[0] = scan::tests::page(&image::GrayImage::new(640, 480));
    scan.warnings = vec!["Check quantities.".into(), "Check skipped lines.".into()];
    data.imports.accept_rescan(0, 1, scan).unwrap();
    let mut storage = Storage::open(Path::new(":memory:")).unwrap();
    storage.save(&data).unwrap();
    let mut data = storage.load().unwrap().unwrap();
    assert_eq!(data.imports.pending[1], before[1]);
    let draft = &data.imports.pending[0];
    assert_eq!(draft.filename, "scan.pdf");
    assert_eq!(draft.store, Some(1));
    assert_eq!(draft.pages[0], before[0].pages[0]);
    assert_eq!(draft.pages[2..], before[0].pages[2..]);
    assert_eq!(draft.rows[..2], before[0].rows[..2]);
    assert_eq!(draft.rows[4..], before[0].rows[2..]);
    assert!(draft.pages[1].guided);
    assert_eq!(draft.pages[1].decode().unwrap().dimensions(), (640, 480));
    assert!(!draft.is_manual_page(1));
    assert!(!draft.page_reviewed(1));
    assert!(draft.page_reviewed(3));
    assert_eq!(draft.pending_manual_pages().collect::<Vec<_>>(), [4]);
    assert!(!draft.checked);
    assert_eq!(
        draft.warnings,
        ["Check quantities.", "Check skipped lines."]
    );
    let rows = &draft.rows[2..4];
    assert!(
        rows.iter()
            .all(|row| row.source.scan.as_ref().unwrap().page == 1)
    );
    assert_eq!(rows[0].source.location, "Page 2 · block 2 · row 8");
    assert_eq!(rows[1].source.location, "Page 2 · block 2 · row 9");
    assert_eq!(rows[0].quantity, "5");
    assert_eq!(rows[0].choice, Choice::Auto);
    assert_eq!(rows[1].choice, Choice::Skip);

    // The guided page may be rotated or straightened. Warn about the filename
    // without treating another version as an exact copy or overwriting edits.
    let accepted = draft.clone();
    data.imports.queue("scan.pdf".into(), order).unwrap();
    assert_eq!(data.imports.pending[0], accepted);
    assert!(
        data.imports.pending[2]
            .warnings
            .iter()
            .any(|w| w.contains("Similar file"))
    );
}

#[test]
fn manual_and_rescanned_products_share_duplicate_special_and_final_checks() {
    let mut data = queued(manual_order());
    let draft = &mut data.imports.pending[0];
    draft
        .set_manual_item(0, &data.products[0], "3".into(), Some(true))
        .unwrap();
    // Even a legacy store-wide preference must not save a manual choice.
    draft.remember = true;
    draft.rows[0].scope = None;
    let mut scan = preview();
    let unclear = &mut scan.lines[1];
    unclear.scan.as_mut().unwrap().empty = false;
    unclear.scan.as_mut().unwrap().check_special = true;
    unclear.retry_name = "Large rolls".into();
    data.imports.accept_rescan(0, 0, scan).unwrap();
    let draft = &data.imports.pending[0];
    let review = draft.review_with(&data, Some(&mut SuggestionCache::default()));
    assert_eq!(
        review.issues,
        [
            Some(Issue::Duplicate),
            Some(Issue::Quantity),
            Some(Issue::Duplicate)
        ]
    );
    assert_eq!(review.suggestions[1], Some(2));
    assert!(data.apply_import(0, false).is_err());

    let draft = &mut data.imports.pending[0];
    draft.rows[0].choice = Choice::Skip;
    draft.rows[1].quantity = "7".into();
    assert_eq!(
        data.imports.pending[0].review(&data).issues[1],
        Some(Issue::Product)
    );
    let row = &mut data.imports.pending[0].rows[1];
    row.choice = Choice::Product(2);
    row.scope = Some(Scope::Once);
    assert_eq!(
        data.imports.pending[0].review(&data).issues[1],
        Some(Issue::Special)
    );
    data.imports.pending[0].rows[1].special_verified = true;
    assert!(data.apply_import(0, false).is_err());
    data.imports.pending[0].checked = true;
    data.apply_import(0, false).unwrap();
    assert_eq!(data.totals(1), (0, 3));
    assert_eq!(data.totals(2), (7, 0));
    assert!(data.imports.aliases.is_empty());
}

#[test]
fn invalid_previews_and_wrong_targets_leave_the_draft_intact() {
    let mut data = queued(mixed_order());
    let draft = &mut data.imports.pending[0];
    draft.finish_manual_page(1).unwrap();
    draft.checked = true;
    let before = data.imports.clone();
    let mut reject = |file, page, scan| {
        assert!(data.imports.accept_rescan(file, page, scan).is_err());
        assert_eq!(data.imports, before);
    };
    reject(1, 1, preview());
    reject(0, 2, preview());
    reject(0, 0, preview());
    reject(0, 1, manual_order());
    let mut invalid = preview();
    invalid.pages.push(invalid.pages[0].clone());
    reject(0, 1, invalid);
    let mut invalid = preview();
    invalid.pages[0].guided = true;
    reject(0, 1, invalid);
    let mut invalid = preview();
    invalid.pages[0].width += 1; // JPEG disagrees with its metadata.
    reject(0, 1, invalid);
    let mut invalid = preview();
    invalid.lines[0].scan = None;
    reject(0, 1, invalid);
    let mut invalid = preview();
    invalid.lines[1].manual_page = Some(0);
    reject(0, 1, invalid);
    let mut invalid = preview();
    invalid.lines[1].scan.as_mut().unwrap().page = 1;
    reject(0, 1, invalid);
    let mut invalid = preview();
    invalid.lines[1].scan.as_mut().unwrap().order.x = u32::MAX;
    reject(0, 1, invalid);
    let mut blanks = preview();
    blanks.lines.remove(0);
    reject(0, 1, blanks);

    data.imports.accept_rescan(0, 1, preview()).unwrap();
    let accepted = data.imports.clone();
    assert!(data.imports.accept_rescan(0, 1, preview()).is_err());
    assert_eq!(data.imports, accepted);

    // A stale manual flag never authorises replacing existing automatic cells.
    data.imports.pending[0].pages[0].manual_reason = Some("Missing heading.".into());
    let inconsistent = data.imports.clone();
    assert!(data.imports.accept_rescan(0, 0, preview()).is_err());
    assert_eq!(data.imports, inconsistent);
}

#[test]
fn combined_line_limit_includes_existing_manual_entries_and_blank_cells() {
    let mut data = queued(manual_order());
    data.imports.pending[0]
        .set_manual_item(0, &data.products[0], "3".into(), None)
        .unwrap();
    let mut scan = preview();
    scan.lines.resize(MAX_LINES, scan.lines[1].clone());
    let before = data.imports.clone();
    assert!(data.imports.accept_rescan(0, 0, scan.clone()).is_err());
    assert_eq!(data.imports, before);
    scan.lines.pop();
    data.imports.accept_rescan(0, 0, scan).unwrap();
    assert_eq!(data.imports.pending[0].rows.len(), MAX_LINES);
    data.validate().unwrap();
}

#[test]
fn queue_capacity_counts_the_replacement_instead_of_both_page_images() {
    let mut data = queued(manual_order());
    let original = data.imports.pending[0].clone();
    let size = original.pages[0].bytes();
    data.imports
        .pending
        .resize(scan::QUEUE_LIMIT / size, original.clone());

    let mut larger = preview();
    let noisy = image::GrayImage::from_fn(640, 400, |x, y| image::Luma([(x * y) as u8]));
    larger.pages[0] = scan::tests::page(&noisy);
    assert!(larger.pages[0].bytes() > 2 * size);
    assert!(data.imports.accept_rescan(0, 0, larger).is_err());
    assert_eq!(data.imports.pending[0], original);
    data.imports.accept_rescan(0, 0, preview()).unwrap();
    data.validate().unwrap();
}
