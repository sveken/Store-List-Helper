use super::*;
mod rescan;

fn manual_order() -> ParsedOrder {
    let mut order = scan::tests::scanned_order();
    order.lines.clear();
    order.pages[0].manual_reason = Some("Order heading missing.".into());
    order
}

fn mixed_order() -> ParsedOrder {
    let mut order = scan::tests::scanned_order();
    order.lines[0].name = "Small rolls".into();
    order.lines[0].quantity = 4;
    order.pages.extend(manual_order().pages);
    order
}

fn queued(order: ParsedOrder) -> Workspace {
    let mut data = workspace();
    data.imports.queue("scan.pdf".into(), order).unwrap();
    data.imports.pending[0].set_store(Some(1));
    data
}

#[test]
fn manual_pages_keep_progress_and_require_each_page_and_the_final_check() {
    let mut order = manual_order();
    order.pages.push(order.pages[0].clone());
    let mut data = queued(order.clone());
    let mut storage = Storage::open(Path::new(":memory:")).unwrap();
    storage.save(&data).unwrap();

    let draft = &mut data.imports.pending[0];
    draft
        .set_manual_item(0, &data.products[0], "3".into(), Some(true))
        .unwrap();
    draft.finish_manual_page(0).unwrap();
    storage.save(&data).unwrap();
    let mut data = storage.load().unwrap().unwrap();
    assert!(data.imports.queue("scan.pdf".into(), order).is_err());
    assert!(data.imports.pending[0].page_reviewed(0));
    data.imports.pending[0].checked = true;
    assert!(data.apply_import(0, false).is_err());

    // A blank second page still needs an explicit review.
    data.imports.pending[0].finish_manual_page(1).unwrap();
    assert!(data.apply_import(0, false).is_err());
    data.imports.pending[0].checked = true;
    data.apply_import(0, false).unwrap();
    assert_eq!(data.totals(1), (0, 3));
}

#[test]
fn mixed_scans_block_omitted_pages_and_duplicate_products_across_pages() {
    let order = mixed_order();
    let mut data = queued(order.clone());
    let draft = &mut data.imports.pending[0];
    draft.rows[0].special_verified = true;
    draft.checked = true;
    assert!(data.apply_import(0, false).is_err());

    let draft = &mut data.imports.pending[0];
    draft
        .set_manual_item(1, &data.products[0], "2".into(), None)
        .unwrap();
    draft.finish_manual_page(1).unwrap();
    draft.checked = true;
    assert!(data.imports.queue("scan.pdf".into(), order).is_err());
    assert_eq!(
        data.imports.pending[0].review(&data).issues[0],
        Some(Issue::Duplicate)
    );
    assert!(data.apply_import(0, false).is_err());

    let draft = &mut data.imports.pending[0];
    draft
        .set_manual_item(1, &data.products[0], String::new(), None)
        .unwrap();
    assert!(!draft.page_reviewed(1));
    assert!(!draft.checked);
    draft
        .set_manual_item(1, &data.products[1], "2".into(), Some(true))
        .unwrap();
    draft.finish_manual_page(1).unwrap();
    draft.checked = true;
    data.apply_import(0, false).unwrap();
    assert_eq!(data.totals(1), (4, 0));
    assert_eq!(data.totals(2), (0, 2));
}

#[test]
fn empty_or_invalid_manual_orders_and_deleted_products_need_attention() {
    let mut data = queued(manual_order());
    let draft = &mut data.imports.pending[0];
    draft.finish_manual_page(0).unwrap();
    draft.checked = true;
    assert!(data.apply_import(0, false).is_err());

    let draft = &mut data.imports.pending[0];
    draft
        .set_manual_item(0, &data.products[0], "2.5".into(), None)
        .unwrap();
    assert!(draft.finish_manual_page(0).is_err());
    draft
        .set_manual_item(0, &data.products[0], "5".into(), Some(true))
        .unwrap();
    draft.finish_manual_page(0).unwrap();
    draft.checked = true;

    // A replacement with the same name must not inherit a manual choice.
    data.imports.clear_product(1);
    data.products[0].id = 3;
    let draft = &data.imports.pending[0];
    assert!(!draft.page_reviewed(0));
    assert!(!draft.checked);
    assert_eq!(draft.review(&data).issues, [Some(Issue::Product)]);
}

#[test]
fn manual_rows_cannot_reference_a_recognised_or_missing_page() {
    let mut data = queued(mixed_order());
    data.imports.pending[0]
        .set_manual_item(1, &data.products[1], "6".into(), None)
        .unwrap();
    data.validate().unwrap();
    for page in [0, 2] {
        let row = data.imports.pending[0].rows.last_mut().unwrap();
        row.source.manual_page = Some(page);
        assert!(data.validate().is_err());
    }
}
