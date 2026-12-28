use super::*;
use crate::{
    import, sample,
    storage::Storage,
    ui::{App, Dialog},
};
use egui::{Context, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Shape};
use std::path::Path;

mod columns;
mod manual;
mod workflow;

fn frame(ctx: &Context, app: &mut App, events: Vec<Event>) -> FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(920., 570.))),
        events,
        ..Default::default()
    };
    app.step = crate::ui::Step::Review;
    ctx.run(input, |ctx| {
        eframe::App::update(app, ctx, &mut eframe::Frame::_new_kittest())
    })
}

#[test]
fn entering_a_quantity_skips_excluded_rows_and_replaces_the_estimate() {
    let ctx = Context::default();
    let mut data = sample::workspace();
    data.sample = false;
    let order = import::paste("4 x Rye loaf\n8 x Oat loaf\n12 x Baguette").unwrap();
    data.imports.queue("list.txt".into(), order).unwrap();
    data.imports.pending[0].rows[1].choice = Choice::Skip;
    let mut app = App::new(&ctx, data, Storage::open(Path::new(":memory:")).unwrap());
    frame(&ctx, &mut app, vec![]);
    ctx.memory_mut(|m| m.request_focus(quantity_id(0, 0)));
    let enter = |modifiers| Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    frame(&ctx, &mut app, vec![enter(egui::Modifiers::NONE)]);
    assert!(ctx.memory(|m| m.has_focus(quantity_id(0, 2))));
    frame(&ctx, &mut app, vec![Event::Text("9".into())]);
    assert_eq!(app.data.imports.pending[0].rows[2].quantity, "9");
    frame(&ctx, &mut app, vec![enter(egui::Modifiers::SHIFT)]);
    assert!(ctx.memory(|m| m.has_focus(quantity_id(0, 0))));
}

#[test]
fn a_quantity_can_be_corrected_digit_by_digit_in_the_issues_filter() {
    let ctx = Context::default();
    let mut data = sample::workspace();
    data.sample = false;
    data.orders.clear();
    let order = import::paste("9 x Rye loaf").unwrap();
    data.imports.queue("fixture.txt".into(), order).unwrap();
    data.imports.pending[0].store = Some(1);
    data.imports.pending[0].rows[0].quantity.clear();
    let storage = Storage::open(Path::new(":memory:")).unwrap();
    let mut app = App::new(&ctx, data, storage);
    app.review.filter = Filter::Issues;
    frame(&ctx, &mut app, vec![]);
    ctx.memory_mut(|m| m.request_focus(quantity_id(0, 0)));
    for digit in ["1", "2"] {
        frame(&ctx, &mut app, vec![Event::Text(digit.into())]);
    }
    assert_eq!(app.data.imports.pending[0].rows[0].quantity, "12");
    assert_eq!(app.storage.load().unwrap(), Some(app.data.clone()));
    app.data.apply_import(0, false).unwrap();
    assert!(app.output_ready());
    let rye = app
        .data
        .products
        .iter()
        .find(|p| p.name == "Rye loaf")
        .unwrap();
    assert_eq!(app.data.order(1, rye.id).quantity, 12);
}

const SUGGESTED_PRODUCT: &str = "Stoneground Sourdough Loaf";

fn suggestion_app(ctx: &Context) -> (App, i64) {
    let mut data = sample::workspace();
    data.sample = false;
    data.orders.clear();
    let product = &mut data.products[0];
    product.name = SUGGESTED_PRODUCT.into();
    let product = product.id;
    data.imports = serde_json::from_value(serde_json::json!({
        "aliases": [{ "store": 2, "name": "former name", "code": "", "size": "", "product": product }],
    }))
    .unwrap();
    let mut order = import::scan::tests::scanned_order();
    order.lines[0].name = "English item".into();
    order.lines[0].retry_name = SUGGESTED_PRODUCT.into();
    order.lines[0].quantity = 4;
    order.lines[0].special = true;
    order.lines[1].name = "Another unknown item".into();
    order.lines[1].scan.as_mut().unwrap().empty = false;
    order.lines[1].quantity = 2;
    data.imports.queue("fixture.png".into(), order).unwrap();
    let draft = &mut data.imports.pending[0];
    draft.store = Some(1);
    draft.checked = true;
    draft.rows[0].quantity = "7".into();
    draft.rows[0].special = false;
    let mut app = App::new(ctx, data, Storage::open(Path::new(":memory:")).unwrap());
    app.review.filter = Filter::Issues;
    (app, product)
}

fn text_rect(output: &FullOutput, label: &str) -> Rect {
    output
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            Shape::Text(text) if text.galley.text() == label => {
                assert!(!text.galley.elided, "Truncated text: {label}");
                let rect = text.visual_bounding_rect();
                clipped.clip_rect.contains_rect(rect).then_some(rect)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Could not see {label}"))
}

fn click(ctx: &Context, app: &mut App, pos: Pos2) {
    for pressed in [true, false] {
        frame(
            ctx,
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
    }
}

fn click_label(ctx: &Context, app: &mut App, label: &str) {
    let output = frame(ctx, app, vec![]);
    click(ctx, app, text_rect(&output, label).center());
}

#[test]
fn using_a_suggestion_once_saves_the_line_and_keeps_other_issues_visible() {
    let ctx = Context::default();
    let (mut app, product) = suggestion_app(&ctx);
    let aliases = app.data.imports.aliases.clone();
    let mut expected = app.data.imports.pending[0].rows[0].clone();
    expected.choice = Choice::Product(product);
    expected.scope = Some(Scope::Once);

    let output = frame(&ctx, &mut app, vec![]);
    let product_rect = text_rect(&output, SUGGESTED_PRODUCT);
    let use_once = text_rect(&output, "Use once");
    assert!(text_rect(&output, "Suggested").bottom() < use_once.top());
    assert!(product_rect.right() < use_once.left());
    click(&ctx, &mut app, use_once.center());

    let draft = &app.data.imports.pending[0];
    assert_eq!(draft.rows[0], expected);
    assert!(!draft.checked);
    assert!(app.dialog.is_none());
    assert_eq!(app.data.imports.aliases, aliases);
    assert_eq!(app.storage.load().unwrap(), Some(app.data.clone()));
    assert_eq!(
        draft.review(&app.data).issues,
        [Some(Issue::Special), Some(Issue::Product)]
    );
    let output = frame(&ctx, &mut app, vec![]);
    text_rect(&output, "Verify flag");
    text_rect(&output, "Choose product…");
}

#[test]
fn the_product_button_opens_the_picker_with_the_same_suggestion_and_other_scopes() {
    let ctx = Context::default();
    let (mut app, product) = suggestion_app(&ctx);
    app.data.imports.pending[0].rows[0].quantity.clear();
    let output = frame(&ctx, &mut app, vec![]);
    assert!(text_rect(&output, "Enter qty").bottom() < text_rect(&output, "Use once").top());
    click(
        &ctx,
        &mut app,
        text_rect(&output, SUGGESTED_PRODUCT).center(),
    );
    assert!(matches!(app.dialog, Some(Dialog::Pick(_))));
    assert_eq!(app.data.imports.pending[0].rows[0].choice, Choice::Auto);

    // Let the centered modal settle at its measured size before clicking inside it.
    frame(&ctx, &mut app, vec![]);
    let output = frame(&ctx, &mut app, vec![]);
    click(&ctx, &mut app, text_rect(&output, "This store").center());
    let output = frame(&ctx, &mut app, vec![]);
    let suggested = text_rect(&output, &format!("Suggested    ·    {SUGGESTED_PRODUCT}"));
    assert!(suggested.top() < text_rect(&output, "English muffins").top());
    click(&ctx, &mut app, suggested.center());

    let row = &app.data.imports.pending[0].rows[0];
    assert_eq!(row.choice, Choice::Product(product));
    assert_eq!(row.scope, Some(Scope::Store));
    assert!(row.quantity.is_empty());
    assert!(app.dialog.is_none());
}
