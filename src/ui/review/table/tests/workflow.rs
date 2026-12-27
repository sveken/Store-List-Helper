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
    App::new(ctx, data, Storage::open(Path::new(":memory:")).unwrap())
}

fn click_label(ctx: &Context, app: &mut App, label: &str) {
    let output = frame(ctx, app, vec![]);
    click(ctx, app, text_rect(&output, label).center());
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
    frame(&ctx, &mut app, vec![Event::Text("oat".into())]);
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
    let mut app = App::new(&ctx, data, Storage::open(Path::new(":memory:")).unwrap());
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
