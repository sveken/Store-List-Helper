use super::*;
use crate::ui::review::manual::field_id;

pub(super) fn manual_app(ctx: &Context, mixed: bool) -> App {
    let mut data = sample::workspace();
    data.sample = false;
    data.orders.clear();
    let mut order = import::scan::tests::scanned_order();
    let mut manual = order.pages[0].clone();
    manual.manual_reason = Some("Could not verify the Order column.".into());
    if mixed {
        order.lines[0].quantity = 3;
        order.lines[0].scan.as_mut().unwrap().check_special = false;
        order
            .warnings
            .push("Check names and skipped lines against the scan.".into());
    } else {
        order.pages.clear();
        order.lines.clear();
    }
    order.pages.push(manual);
    data.imports.queue("fixture.pdf".into(), order).unwrap();
    data.imports.pending[0].set_store(Some(1));
    review_app(ctx, data, Storage::open(Path::new(":memory:")).unwrap())
}

#[test]
fn entering_an_unreadable_page_beside_the_catalogue_survives_reopening() {
    let ctx = Context::default();
    let mut app = manual_app(&ctx, false);
    click_label(&ctx, &mut app, "Review page 1");
    frame(&ctx, &mut app, vec![]);
    let output = frame(&ctx, &mut app, vec![]);
    text_rect(&output, "Manual entry");
    text_rect(&output, "No orders on this page");
    let field = ctx.read_response(field_id(0, 0, 1)).unwrap().rect;
    click(&ctx, &mut app, field.center());
    frame(&ctx, &mut app, vec![Event::Text("12".into())]);
    assert_eq!(app.data.imports.pending[0].rows[0].quantity, "12");
    let x = text_rect(&output, "Special").center().x;
    click(&ctx, &mut app, pos2(x, field.center().y));
    assert!(app.data.imports.pending[0].rows[0].special);
    assert_eq!(app.storage.load().unwrap(), Some(app.data.clone()));
    click_label(&ctx, &mut app, "Finish page");
    assert!(app.dialog.is_none());
    click_label(&ctx, &mut app, "Checked against scan");
    assert!(app.data.imports.pending[0].checked);
    click_label(&ctx, &mut app, "Apply store order");
    assert!(app.data.imports.pending.is_empty());
    assert_eq!(app.data.order(1, 1).quantity, 12);
    assert!(app.data.order(1, 1).special);
}

#[test]
fn manual_scan_quantity_inherits_the_group_tick_until_the_operator_clears_it() {
    let ctx = Context::default();
    let mut app = manual_app(&ctx, false);
    for store in &mut app.data.stores[..2] {
        store.specials_group = Some("Coast".into());
    }
    app.data.set_order(
        2,
        1,
        crate::model::Order {
            quantity: 3,
            special: true,
        },
    );
    click_label(&ctx, &mut app, "Review page 1");
    frame(&ctx, &mut app, vec![]);
    let output = frame(&ctx, &mut app, vec![]);
    let field = ctx.read_response(field_id(0, 0, 1)).unwrap().rect;
    click(&ctx, &mut app, field.center());
    frame(&ctx, &mut app, vec![Event::Text("5".into())]);
    assert_eq!(app.data.imports.pending[0].review(&app.data).special, 5);
    let x = text_rect(&output, "Special").center().x;
    click(&ctx, &mut app, pos2(x, field.center().y));
    assert_eq!(app.data.imports.pending[0].review(&app.data).regular, 5);
    assert_eq!(app.data.totals(1), (0, 3));
    click_label(&ctx, &mut app, "Finish page");
    click_label(&ctx, &mut app, "Checked against scan");
    click_label(&ctx, &mut app, "Apply store order");
    assert_eq!(app.data.totals(1), (8, 0));
}

#[test]
fn changing_a_checked_manual_line_requires_reviewing_the_page_again() {
    let ctx = Context::default();
    let mut app = manual_app(&ctx, false);
    click_label(&ctx, &mut app, "Review page 1");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Rotate");
    let id = field_id(0, 0, 1);
    let field = ctx.read_response(id).unwrap().rect;
    click(&ctx, &mut app, field.center());
    frame(&ctx, &mut app, vec![Event::Text("0".into())]);
    click_label(&ctx, &mut app, "Search catalogue");
    frame(&ctx, &mut app, vec![Event::Text("Rye".into())]);
    click_label(&ctx, &mut app, "Finish page");
    assert!(app.dialog.is_some());
    assert!(!app.data.imports.pending[0].page_reviewed(0));
    frame(&ctx, &mut app, vec![]);
    assert!(ctx.memory(|m| m.has_focus(id)));
    frame(&ctx, &mut app, vec![Event::Text("4".into())]);
    assert_eq!(app.data.imports.pending[0].rows[0].quantity, "4");
    frame(
        &ctx,
        &mut app,
        vec![Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(ctx.memory(|m| m.has_focus(field_id(0, 0, 2))));
    click_label(&ctx, &mut app, "Finish page");
    click_label(&ctx, &mut app, "Checked against scan");
    assert!(app.data.imports.pending[0].checked);
    let field = ctx.read_response(quantity_id(0, 0)).unwrap().rect;
    click(&ctx, &mut app, field.center());
    frame(&ctx, &mut app, vec![Event::Text("7".into())]);
    let draft = &app.data.imports.pending[0];
    assert_eq!(draft.rows[0].quantity, "7");
    assert!(!draft.checked);
    assert!(!draft.page_reviewed(0));
    click_label(&ctx, &mut app, "Page 1   ·   Manual entry");
    frame(&ctx, &mut app, vec![]);
    assert!(ctx.memory(|m| m.has_focus(id)));
    click_label(&ctx, &mut app, "Finish page");
    assert!(!app.data.imports.pending[0].checked);
    assert!(app.data.imports.pending[0].page_reviewed(0));
}

#[test]
fn mixed_document_advances_through_each_unread_page_before_apply() {
    let ctx = Context::default();
    let mut app = manual_app(&ctx, true);
    for store in &mut app.data.stores {
        store.specials_group = Some("Coast".into());
    }
    // Several scan warnings must not push the review actions off-screen.
    let draft = &mut app.data.imports.pending[0];
    draft.pages.push(draft.pages[1].clone());
    draft
        .warnings
        .push("Check faded rows and incomplete headings. ".repeat(14));
    frame(&ctx, &mut app, vec![]);
    let output = frame(&ctx, &mut app, vec![]);
    let apply = text_rect(&output, "Apply store order");
    let status = text_rect(&output, "Saved locally");
    assert!(apply.bottom() + 32. < status.top(), "{apply:?} {status:?}");
    click_label(&ctx, &mut app, "Checked against scan");
    assert!(!app.data.imports.pending[0].checked);
    click_label(&ctx, &mut app, "Review page 2");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "No orders on this page");
    assert!(app.data.imports.pending[0].page_reviewed(1));
    assert!(!app.data.imports.pending[0].page_reviewed(2));
    text_rect(&frame(&ctx, &mut app, vec![]), "3 / 3");
    click_label(&ctx, &mut app, "No orders on this page");
    assert!(app.dialog.is_none());
    assert!(app.data.imports.pending[0].page_reviewed(2));
    click_label(&ctx, &mut app, "Checked against scan");
    click_label(&ctx, &mut app, "Apply store order");
    assert_eq!(app.data.order(1, 7).quantity, 3);
}
