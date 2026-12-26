use super::super::tests::fixture;
use super::*;
use egui::RawInput;

fn frame(ctx: &Context, app: &mut App, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(920., 570.),
        )),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        app.receive_paste(ctx);
        if let Some(Dialog::Paste(mut paste)) = app.dialog.take()
            && !app.paste_dialog(ctx, &mut paste)
        {
            app.dialog = Some(Dialog::Paste(paste));
        }
    });
}

#[test]
fn direct_paste_previews_once_and_cancel_leaves_no_order() {
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    let body = "Hello\nFor Monday delivery\n3 x Rye loaf\n1 x Oat loaf\nTotal: 2 lines, 4 packs\nTuesday delivery";
    frame(&ctx, &mut app, vec![Event::Paste(body.into())]);
    frame(&ctx, &mut app, vec![]);
    let Some(Dialog::Paste(paste)) = &app.dialog else {
        panic!("Expected paste preview")
    };
    assert_eq!(paste.text, body);
    let order = paste.parsed.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(*order, import::paste(body).unwrap());
    assert_eq!(order.lines.len(), 2);
    assert_eq!(order.warnings.len(), 1);
    assert!(app.data.imports.pending.is_empty());
    frame(
        &ctx,
        &mut app,
        vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(app.dialog.is_none());
    assert!(app.data.imports.pending.is_empty());
    assert!(app.storage.load().unwrap().is_none());
}

#[test]
fn paste_button_focuses_the_editor_and_refreshes_counts_on_edits() {
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    app.open_paste(String::new());
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![]);
    frame(&ctx, &mut app, vec![Event::Paste("3 x Rye loaf".into())]);
    let Some(Dialog::Paste(paste)) = &app.dialog else {
        panic!("Expected editor")
    };
    assert_eq!(paste.parsed, Some(import::paste("3 x Rye loaf")));
    frame(&ctx, &mut app, vec![Event::Paste("\n4 x Oat loaf".into())]);
    let Some(Dialog::Paste(paste)) = &app.dialog else {
        panic!("Expected editor")
    };
    assert_eq!(
        paste.parsed,
        Some(import::paste("3 x Rye loaf\n4 x Oat loaf"))
    );
}

#[test]
fn oversize_and_malformed_pastes_cannot_queue_a_partial_order() {
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    for text in [
        "x".repeat(import::TEXT_LIMIT + 1),
        "2 x Rye loaf\n1.5 x Rolls".into(),
    ] {
        app.open_paste(text);
        let Some(Dialog::Paste(paste)) = &app.dialog else {
            panic!("Expected editor")
        };
        assert!(matches!(paste.parsed, Some(Err(_))));
        assert!(paste.text.len() <= import::TEXT_LIMIT);
        assert!(app.data.imports.pending.is_empty());
    }
}

#[test]
fn other_screens_and_dialogs_keep_their_own_paste_events() {
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    for step in [Step::Review, Step::Output, Step::Import] {
        app.step = step;
        if step == Step::Import {
            app.dialog = Some(Dialog::Discard);
        }
        let input = RawInput {
            events: vec![Event::Paste("2 x Rye loaf".into())],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            app.receive_paste(ctx);
            assert!(ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Paste(_)))));
            assert!(!matches!(app.dialog, Some(Dialog::Paste(_))));
        });
    }
}
