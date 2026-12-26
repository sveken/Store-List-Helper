use super::*;
use crate::{import, sample, storage::Storage, ui::App};
use egui::{Context, Event, RawInput};
use std::path::Path;

fn frame(ctx: &Context, app: &mut App, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(900., 520.))),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| app.review_screen(ui));
    });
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
