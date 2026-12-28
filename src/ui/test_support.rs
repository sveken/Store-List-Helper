use super::App;
use eframe::egui::{
    Context, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, pos2, vec2,
};

pub(super) fn frame(ctx: &Context, app: &mut App, events: Vec<Event>) -> FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(920., 570.))),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        eframe::App::update(app, ctx, &mut eframe::Frame::_new_kittest())
    })
}

pub(super) fn text_rect(output: &FullOutput, label: &str) -> Rect {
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

pub(super) fn click(ctx: &Context, app: &mut App, pos: Pos2) {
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

pub(super) fn click_label(ctx: &Context, app: &mut App, label: &str) {
    let output = frame(ctx, app, vec![]);
    click(ctx, app, text_rect(&output, label).center());
}
