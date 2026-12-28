use super::*;
use crate::{
    import,
    report::{Command, Layout as PrintLayout},
    sample,
    storage::Storage,
    ui::{App, Dialog, Step, test_support::*},
};
use std::path::Path;

fn output_app(ctx: &Context, data: Workspace) -> App {
    let mut storage = Storage::open(Path::new(":memory:")).unwrap();
    storage.save(&data).unwrap();
    storage
        .save_layout(
            1,
            PrintLayout {
                hide_page_totals: true,
                ..Default::default()
            },
        )
        .unwrap();
    let mut app = App::new(ctx, data, storage);
    app.step = Step::Output;
    app
}

fn selection(app: &mut App) -> &mut PrintSelection {
    let Some(Dialog::Print(selection)) = &mut app.dialog else {
        panic!("Expected the list chooser");
    };
    selection
}

#[test]
fn print_pdf_and_email_use_the_same_filtered_pages_at_minimum_window_size() {
    for (button, target, action) in [
        ("Print lists…", Destination::Printer, "Choose printer…"),
        ("Export PDF…", Destination::Pdf, "Save as…"),
        ("Email PDF…", Destination::Email, "Create email…"),
    ] {
        let ctx = Context::default();
        let mut data = sample::highlighted_workspace();
        data.orders.retain(|k, _| *k == (1, 3));
        let mut app = output_app(&ctx, data);
        click_label(&ctx, &mut app, "Hide empty stores");
        click_label(&ctx, &mut app, "Hide unordered products");
        click_label(&ctx, &mut app, button);
        frame(&ctx, &mut app, vec![]);
        let output = frame(&ctx, &mut app, vec![]);
        text_rect(&output, action);
        let selected = selection(&mut app);
        assert!(selected.destination == target);
        assert!(!selected.lists[2].selected);
        let pages = selected.take_pages();
        assert_eq!(pages.len(), 2);
        let contains = |page: usize, label| {
            pages[page]
                .commands
                .iter()
                .any(|c| matches!(c, Command::Text { text, .. } if text == label))
        };
        assert!(contains(0, "Master list") && contains(1, "Inside list"));
        assert!(contains(0, "Page total") && !contains(1, "Page total"));
        assert!(contains(1, "Seeded loaf") && contains(1, "6 SP"));
        assert!(!contains(1, "Baguette") && !contains(1, "Hilltop"));
        assert!(pages[1].commands.iter().any(
            |c| matches!(c, Command::Fill { rgb, .. } if *rgb == crate::report::SPECIAL_YELLOW)
        ));
    }
}

#[test]
fn pending_reviews_block_all_current_order_exports() {
    let ctx = Context::default();
    let mut data = sample::workspace();
    data.imports
        .queue("new.txt".into(), import::paste("4 x Rye loaf").unwrap())
        .unwrap();
    let mut app = output_app(&ctx, data);
    for button in ["Export Excel…", "Export PDF…", "Email PDF…", "Print lists…"] {
        click_label(&ctx, &mut app, button);
        assert!(app.dialog.is_none());
        assert!(app.output_result.is_none());
    }
}

#[test]
fn switching_to_email_keeps_the_selection_and_requires_a_list() {
    let ctx = Context::default();
    let mut app = output_app(&ctx, sample::workspace());
    click_label(&ctx, &mut app, "Export PDF…");
    frame(&ctx, &mut app, vec![]);
    selection(&mut app).lists[0].selected = false;
    click_label(&ctx, &mut app, "Email PDF");
    assert!(selection(&mut app).destination == Destination::Email);
    assert!(!selection(&mut app).lists[0].selected);
    for item in &mut selection(&mut app).lists {
        item.selected = false;
    }
    click_label(&ctx, &mut app, "Create email…");
    assert!(matches!(app.dialog, Some(Dialog::Print(_))));
    click_label(&ctx, &mut app, "Cancel");
    assert!(app.dialog.is_none());
    assert!(app.output_result.is_none());
}

#[test]
fn history_exports_the_viewed_delivery_without_restoring_it() {
    let ctx = Context::default();
    let mut app = output_app(&ctx, sample::workspace());
    app.data.delivery = "Later delivery".into();
    app.data.orders.clear();
    app.storage.save_archived(&app.data, "New day").unwrap();
    let before = app.data.clone();
    click_label(&ctx, &mut app, "History");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "View…");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Print or export…");
    frame(&ctx, &mut app, vec![]);
    click_label(&ctx, &mut app, "Email PDF");
    let selected = selection(&mut app);
    assert!(selected.destination == Destination::Email);
    assert_eq!(selected.delivery, "Morning delivery");
    let pages = selected.take_pages();
    assert_eq!(pages.len(), 3);
    assert!(
        pages[1]
            .commands
            .iter()
            .any(|command| matches!(command, Command::Text { text, .. } if text == "6 SP"))
    );
    assert_eq!(app.data, before);
    assert_eq!(app.storage.load().unwrap(), Some(before));
}
