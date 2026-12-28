use super::*;
use crate::model::Order;

const RYE_LOAF: i64 = 7;

fn scan_app(ctx: &Context) -> App {
    let mut data = sample::workspace();
    data.sample = false;
    let mut order = import::scan::tests::scanned_order();
    order.lines[0].quantity = 4;
    order.lines[0].scan.as_mut().unwrap().check_special = false;
    data.imports.queue("fixture.png".into(), order).unwrap();
    data.imports.pending[0].set_store(Some(1));
    review_app(ctx, data, Storage::open(Path::new(":memory:")).unwrap())
}

#[test]
fn catalogue_can_create_a_group_and_add_a_second_store_through_search() {
    let ctx = Context::default();
    let mut data = sample::workspace();
    data.sample = false;
    let mut storage = Storage::open(Path::new(":memory:")).unwrap();
    storage.save(&data).unwrap();
    let mut app = review_app(&ctx, data.clone(), storage);
    click_label(&ctx, &mut app, "Catalogue");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Stores");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "This store only");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "New group name");
    frame(&ctx, &mut app, vec![Event::Text("Coast".into())]);
    click_label(&ctx, &mut app, "Create");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Search");
    frame(&ctx, &mut app, vec![Event::Text("Hilltop".into())]);
    click_label(&ctx, &mut app, "This store only");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Coast");
    frame(&ctx, &mut app, vec![]);
    assert_eq!(app.data, data);
    click_label(&ctx, &mut app, "Save catalogue");
    assert!(app.dialog.is_none());
    for store in &app.data.stores[..2] {
        assert_eq!(store.specials_group.as_deref(), Some("Coast"));
    }
    assert!(app.data.stores[2].specials_group.is_none());
    assert!(app.data.order(2, 3).special);
    assert!(!app.data.order(3, 3).special);
    assert_eq!(app.storage.load().unwrap(), Some(app.data.clone()));
    assert_eq!(
        app.storage
            .archived_order(app.storage.history().unwrap()[0].id)
            .unwrap(),
        data
    );

    let output = frame(&ctx, &mut app, vec![]);
    let x = text_rect(&output, "On special").center().x;
    let y = text_rect(&output, "Wholemeal loaf").center().y;
    // Move from the modal to the checkbox before pressing so the scroll area doesn't drag.
    frame(&ctx, &mut app, vec![Event::PointerMoved(pos2(x, y))]);
    click(&ctx, &mut app, pos2(x, y));
    assert_eq!(app.data.totals(2), (9, 12));
    assert!(app.data.order(1, 2).special && app.data.order(2, 2).special);
    assert!(!app.data.order(3, 2).special && !app.data.order(4, 2).special);
    click(&ctx, &mut app, pos2(x, y));
    assert_eq!(app.data.totals(2), (21, 0));
}

#[test]
fn list_manager_previews_and_saves_the_marker_for_one_packing_list() {
    let ctx = Context::default();
    let mut app = scan_app(&ctx);
    click_label(&ctx, &mut app, "Checked against scan");
    let mut expected = app.data.clone();
    click_label(&ctx, &mut app, "Catalogue");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "List Manager");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Inside");
    let output = frame(&ctx, &mut app, vec![]);
    text_rect(&output, "Packing  ·  16 products");
    text_rect(&output, "4 SP");
    click_label(&ctx, &mut app, "SP");
    let select_all = Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    };
    let output = frame(&ctx, &mut app, vec![select_all, Event::Text("SALE".into())]);
    text_rect(&output, "4 SALE");
    click_label(&ctx, &mut app, "Italic");
    click_label(&ctx, &mut app, "Bold");
    click_label(&ctx, &mut app, "Yellow highlight");
    text_rect(&frame(&ctx, &mut app, vec![]), "4 SALE");
    assert_eq!(app.data, expected);
    click_label(&ctx, &mut app, "Save catalogue");
    expected.lists[1].kind = crate::model::ListKind::Packing {
        shortage: false,
        special_marker: "SALE".into(),
        marker_style: crate::model::MarkerStyle {
            bold: true,
            italic: false,
            highlight: true,
        },
    };
    assert_eq!(app.data, expected);
    assert_eq!(app.storage.load().unwrap(), Some(expected));
}

#[test]
fn an_applied_group_special_changes_the_scan_total_and_needs_a_fresh_check() {
    let ctx = Context::default();
    let mut app = scan_app(&ctx);
    app.data.orders.clear();
    for store in &mut app.data.stores[..2] {
        store.specials_group = Some("City".into());
    }
    click_label(&ctx, &mut app, "Checked against scan");
    assert!(app.data.imports.pending[0].checked);
    let mut other = import::paste("8 x Rye loaf").unwrap();
    other.lines[0].special = true;
    app.data.imports.queue("Other".into(), other).unwrap();
    app.data.imports.pending[1].set_store(Some(2));
    app.data.apply_import(1, false).unwrap();
    assert!(!app.data.imports.pending[0].checked);
    assert!(app.data.apply_import(0, false).is_err());
    click_label(&ctx, &mut app, "On special");
    let output = frame(&ctx, &mut app, vec![]);
    text_rect(&output, "Specials group   ·   City   ·   Harbour, Hilltop");
    text_rect(
        &output,
        "0 regular   ·   4 on special   ·   0 lines skipped",
    );
    let field = ctx.read_response(quantity_id(0, 0)).unwrap();
    let heading = output
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            Shape::Text(t) if t.galley.text() == "On special" && t.pos.x > field.rect.right() => {
                Some(t.visual_bounding_rect())
            }
            _ => None,
        })
        .unwrap();
    click(
        &ctx,
        &mut app,
        pos2(heading.center().x, field.rect.center().y),
    );
    assert!(app.data.order(2, RYE_LOAF).special);
    let review = app.data.imports.pending[0].review(&app.data);
    assert_eq!((review.regular, review.special), (4, 0));
    click_label(&ctx, &mut app, "Checked against scan");
    click_label(&ctx, &mut app, "Apply store order");
    assert_eq!(app.data.totals(RYE_LOAF), (12, 0));
}

#[test]
fn a_verified_unclear_mark_needs_review_if_its_inherited_value_changes() {
    let ctx = Context::default();
    let mut app = scan_app(&ctx);
    app.data.orders.clear();
    for store in &mut app.data.stores[..2] {
        store.specials_group = Some("City".into());
    }
    app.data.set_order(
        2,
        RYE_LOAF,
        Order {
            quantity: 7,
            special: true,
        },
    );
    let draft = &mut app.data.imports.pending[0];
    draft.set_store(None);
    draft.rows[0].source.scan.as_mut().unwrap().check_special = true;
    click_label(&ctx, &mut app, "Verify flag");
    assert_eq!(app.data.imports.pending[0].review(&app.data).todo(), 0);

    app.data.imports.pending[0].set_store(Some(1));
    let review = app.data.imports.pending[0].review(&app.data);
    assert_eq!(review.special, 4);
    assert_eq!(review.issues[0], Some(Issue::Special));
    click_label(&ctx, &mut app, "Verify flag");
    click_label(&ctx, &mut app, "Checked against scan");
    app.data = app.storage.load().unwrap().unwrap();
    let draft = &app.data.imports.pending[0];
    assert!(draft.can_apply(&draft.review(&app.data)));

    // Replacing the other store's order removes the only source of the tick.
    let other = import::paste("8 x Rye loaf").unwrap();
    app.data.imports.queue("Other".into(), other).unwrap();
    app.data.imports.pending[1].set_store(Some(2));
    app.data.apply_import(1, true).unwrap();
    let review = app.data.imports.pending[0].review(&app.data);
    assert_eq!(review.regular, 4);
    assert_eq!(review.issues[0], Some(Issue::Special));
    assert!(app.data.apply_import(0, false).is_err());
    click_label(&ctx, &mut app, "Verify flag");
    click_label(&ctx, &mut app, "Checked against scan");
    click_label(&ctx, &mut app, "Apply store order");
    assert_eq!(app.data.totals(RYE_LOAF), (12, 0));
}

#[test]
fn editing_a_checked_scan_blocks_apply_until_it_is_checked_again() {
    let ctx = Context::default();
    let mut app = scan_app(&ctx);
    app.data.orders.clear();
    let output = frame(&ctx, &mut app, vec![]);
    let check = text_rect(&output, "Checked against scan");
    let apply = text_rect(&output, "Apply store order");
    assert!(check.y_range().contains(apply.center().y));
    assert!(
        (0.0..48.0).contains(&(apply.left() - check.right())),
        "Check {check:?}, Apply {apply:?}"
    );
    click(&ctx, &mut app, check.center());
    let draft = &app.data.imports.pending[0];
    assert!(draft.can_apply(&draft.review(&app.data)));

    let quantity = ctx.read_response(quantity_id(0, 0)).unwrap();
    click(&ctx, &mut app, quantity.rect.center());
    frame(&ctx, &mut app, vec![Event::Text("9".into())]);
    let output = frame(&ctx, &mut app, vec![]);
    let draft = &app.data.imports.pending[0];
    assert_eq!(draft.rows[0].quantity, "9");
    assert!(!draft.checked);
    text_rect(&output, "Order changed. Check it against the scan again.");
    click(
        &ctx,
        &mut app,
        text_rect(&output, "Apply store order").center(),
    );
    assert_eq!(app.data.imports.pending.len(), 1);
    assert!(app.data.orders.is_empty());
    assert!(app.review.error.is_none());

    click_label(&ctx, &mut app, "Checked against scan");
    click_label(&ctx, &mut app, "Apply store order");
    assert!(app.data.imports.pending.is_empty());
    assert_eq!(app.data.order(1, RYE_LOAF).quantity, 9);
    assert_eq!(app.storage.load().unwrap(), Some(app.data.clone()));
}

#[test]
fn clicking_the_review_count_reveals_issues_hidden_by_search() {
    let ctx = Context::default();
    let mut app = scan_app(&ctx);
    app.data.imports.pending[0].rows[0].quantity.clear();
    click_label(&ctx, &mut app, "Checked against scan");
    assert!(!app.data.imports.pending[0].checked);
    click_label(&ctx, &mut app, "Search name or code");
    for letter in ["o", "a", "t"] {
        frame(&ctx, &mut app, vec![Event::Text(letter.into())]);
    }
    assert_eq!(app.review.search, "oat");
    let output = frame(&ctx, &mut app, vec![]);
    text_rect(&output, "No items match this filter.");
    let count = text_rect(&output, "1 line still needs review");
    click(&ctx, &mut app, count.center());
    assert!(app.review.filter == Filter::Issues);
    assert!(app.review.search.is_empty());
    text_rect(&frame(&ctx, &mut app, vec![]), "Enter qty");
}

#[test]
fn switching_store_revokes_the_check_and_updates_the_action_and_summary() {
    let ctx = Context::default();
    let mut app = scan_app(&ctx);
    app.data.orders.retain(|&(store, _), _| store != 2);
    click_label(&ctx, &mut app, "Checked against scan");
    text_rect(&frame(&ctx, &mut app, vec![]), "Replace store order…");

    click_label(&ctx, &mut app, "Harbour");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Hilltop");
    let output = frame(&ctx, &mut app, vec![]);
    assert_eq!(app.data.imports.pending[0].store, Some(2));
    assert!(!app.data.imports.pending[0].checked);
    text_rect(&output, "Apply store order");
    let total = text_rect(&output, "4 packs");
    assert!(output.shapes.iter().any(|item| matches!(&item.shape,
        Shape::Text(text) if text.galley.text() == "Hilltop"
            && text.visual_bounding_rect().y_range().contains(total.center().y)
    )));
    let notice = "Order changed. Check it against the scan again.";
    text_rect(&output, notice);
    click_label(&ctx, &mut app, "Checked against scan");
    click_label(&ctx, &mut app, "Checked against scan");
    let output = frame(&ctx, &mut app, vec![]);
    assert!(!app.data.imports.pending[0].checked);
    assert!(!output.shapes.iter().any(|item| matches!(&item.shape,
        Shape::Text(text) if text.galley.text() == notice
    )));
}

#[test]
fn filtered_totals_include_hidden_lines_and_exclude_skipped_marks_and_blanks() {
    let ctx = Context::default();
    let mut app = scan_app(&ctx);
    let draft = &mut app.data.imports.pending[0];
    let mut special = draft.rows[0].clone();
    special.source.name = "Seeded loaf".into();
    special.source.quantity = 6;
    special.quantity = "6".into();
    special.special = true;
    draft.rows.push(special);
    let mut skipped = draft.rows[0].clone();
    skipped.source.name = "Baguette".into();
    skipped.choice = Choice::Skip;
    draft.rows.push(skipped);

    click_label(&ctx, &mut app, "On special");
    let output = frame(&ctx, &mut app, vec![]);
    let total = text_rect(&output, "10 packs");
    let breakdown = text_rect(&output, "4 regular   ·   6 on special   ·   1 line skipped");
    assert!(breakdown.top() > total.bottom());
    assert!(breakdown.right() < text_rect(&output, "Checked against scan").left());
    let quantity = ctx.read_response(quantity_id(0, 2)).unwrap();
    click(&ctx, &mut app, quantity.rect.center());
    frame(&ctx, &mut app, vec![Event::Text("8".into())]);
    let output = frame(&ctx, &mut app, vec![]);
    text_rect(&output, "3 lines   /   14 packs estimated");
    text_rect(&output, "12 packs");
    text_rect(&output, "4 regular   ·   8 on special   ·   1 line skipped");
}

#[test]
fn text_warnings_require_acknowledgement_beside_apply() {
    let ctx = Context::default();
    let mut data = sample::workspace();
    data.sample = false;
    data.orders.clear();
    let order = import::paste("4 x Rye loaf\nTotal: 1 line, 6 packs").unwrap();
    let warning = order.warnings[0].clone();
    data.imports.queue("order.txt".into(), order).unwrap();
    data.imports.pending[0].set_store(Some(1));
    let mut app = review_app(&ctx, data, Storage::open(Path::new(":memory:")).unwrap());
    let output = frame(&ctx, &mut app, vec![]);
    let check = text_rect(&output, "Warnings reviewed");
    let apply = text_rect(&output, "Apply store order");
    assert!(text_rect(&output, &warning).bottom() < text_rect(&output, "Rye loaf").top());
    assert!(check.y_range().contains(apply.center().y));
    click(&ctx, &mut app, apply.center());
    assert!(app.data.orders.is_empty());
    click(&ctx, &mut app, check.center());
    click_label(&ctx, &mut app, "Apply store order");
    assert_eq!(app.data.order(1, RYE_LOAF).quantity, 4);
}

#[test]
fn replacing_an_order_waits_for_confirmation_and_only_changes_the_chosen_store() {
    let ctx = Context::default();
    let mut app = scan_app(&ctx);
    click_label(&ctx, &mut app, "Checked against scan");
    let before = app.data.clone();
    click_label(&ctx, &mut app, "Replace store order…");
    assert!(matches!(app.dialog, Some(Dialog::Replace(0))));
    assert_eq!(app.data, before);
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Cancel");
    assert!(app.dialog.is_none());
    assert_eq!(app.data, before);
    assert_eq!(app.storage.load().unwrap(), Some(before.clone()));

    click_label(&ctx, &mut app, "Replace store order…");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Replace order");
    assert!(app.dialog.is_none());
    assert!(app.data.imports.pending.is_empty());
    let mut expected = before.orders;
    expected.retain(|&(store, _), _| store != 1);
    expected.insert(
        (1, RYE_LOAF),
        Order {
            quantity: 4,
            special: false,
        },
    );
    assert_eq!(app.data.orders, expected);
    assert_eq!(app.storage.load().unwrap(), Some(app.data.clone()));
}
