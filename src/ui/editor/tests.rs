use super::*;
use egui::{Context, Event, Key, Modifiers, RawInput};

#[test]
fn blank_and_zero_clear_but_invalid_or_overlarge_values_are_rejected() {
    for (text, n) in [("", 0), ("0", 0), (" 23 ", 23), ("9999", 9999)] {
        assert_eq!(quantity(text), Ok(n));
    }
    for text in ["-1", "1e3", "12.3", "10000", "12 packs"] {
        assert!(quantity(text).is_err());
    }
}

fn frame(ctx: &Context, editor: &mut Editor, data: &mut Workspace, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(620.0, 650.0))),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            editor.show(ui, data);
        });
    });
}

fn press(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn enter_advances_to_the_next_filtered_product_and_replaces_its_quantity() {
    let ctx = Context::default();
    configure(&ctx);
    let mut editor = Editor {
        search: "rolls".into(),
        ..Default::default()
    };
    let mut data = crate::sample::workspace();
    frame(&ctx, &mut editor, &mut data, vec![]);
    ctx.memory_mut(|m| m.request_focus(field_id(1, 4)));
    frame(&ctx, &mut editor, &mut data, vec![press(Key::Enter)]);
    assert!(ctx.memory(|m| m.has_focus(field_id(1, 5))));
    frame(&ctx, &mut editor, &mut data, vec![press(Key::Enter)]);
    assert!(ctx.memory(|m| m.has_focus(field_id(1, 10))));
    frame(&ctx, &mut editor, &mut data, vec![Event::Text("23".into())]);
    assert_eq!(data.order(1, 10).quantity, 23);
    assert_eq!(data.order(1, 6).quantity, 4);
}

#[test]
fn a_new_quantity_inherits_a_shared_special_without_changing_the_other_store() {
    let ctx = Context::default();
    configure(&ctx);
    let mut editor = Editor::default();
    let mut data = crate::sample::workspace();
    data.stores[0].specials_group = Some("City".into());
    data.stores[1].specials_group = Some("City".into());
    data.orders.retain(|&(store, _), _| store != 1);
    assert!(data.order(2, 5).special);
    let other = data.order(2, 5);
    frame(&ctx, &mut editor, &mut data, vec![]);
    assert_eq!(data.order(1, 5), Order::default());
    ctx.memory_mut(|m| m.request_focus(field_id(1, 5)));
    for digit in ["1", "2"] {
        frame(
            &ctx,
            &mut editor,
            &mut data,
            vec![Event::Text(digit.into())],
        );
    }
    assert_eq!(
        data.order(1, 5),
        Order {
            quantity: 12,
            special: true
        }
    );
    assert_eq!(data.order(2, 5), other);
}

#[test]
fn decimal_typed_in_parts_cannot_turn_into_a_larger_special_order() {
    let ctx = Context::default();
    configure(&ctx);
    let mut editor = Editor::default();
    let mut data = crate::sample::workspace();
    let original = data.order(1, 3);
    assert!(original.special);
    frame(&ctx, &mut editor, &mut data, vec![]);
    ctx.memory_mut(|m| m.request_focus(field_id(1, 2)));
    frame(&ctx, &mut editor, &mut data, vec![press(Key::Enter)]);
    for digit in ["1", ".", "5"] {
        frame(
            &ctx,
            &mut editor,
            &mut data,
            vec![Event::Text(digit.into())],
        );
    }
    assert!(editor.warning.is_some());
    assert_eq!(data.order(1, 3), original);
    frame(&ctx, &mut editor, &mut data, vec![press(Key::Enter)]);
    assert_eq!(data.order(1, 3), original);
}
