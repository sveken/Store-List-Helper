use super::*;
use crate::{sample, storage::Storage};
use egui::{DroppedFile, RawInput};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

pub(super) fn fixture(ctx: &Context) -> App {
    let mut data = sample::workspace();
    data.orders.clear();
    data.sample = false;
    let db = Storage::open(Path::new(":memory:")).unwrap();
    App::new(ctx, data, db)
}

#[test]
fn multiple_import_errors_stack_and_scroll_within_a_small_window() {
    let ctx = Context::default();
    configure(&ctx);
    let input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(920.0, 570.0),
        )),
        ..Default::default()
    };
    let errors = vec![format!("{}.pdf — Already waiting for review.", "order".repeat(30)); 8];
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let width = ui.available_width();
            let panel = ui.scope(|ui| screen::import_errors(ui, &errors));
            assert!(!panel.inner);
            let size = panel.response.rect.size();
            assert!(size.x <= width + 1.0, "{size:?}");
            assert!((70.0..=91.0).contains(&size.y), "{size:?}");
        });
    });
}

#[test]
fn cancel_after_worker_finishes_discards_the_whole_batch() {
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    let before = app.data.clone();
    let order = import::paste("3 x Country sourdough").unwrap();
    let (tx, rx) = mpsc::channel();
    app.inbox.loading = Some(rx);
    tx.send(Update::Finished(Box::new(Batch {
        orders: vec![("order.txt".into(), order)],
        ..Default::default()
    })))
    .unwrap();
    app.inbox.cancelled.store(true, Ordering::Relaxed);
    let _ = ctx.run(RawInput::default(), |ctx| app.receive_files(ctx));
    assert!(!app.inbox.busy());
    assert_eq!(app.data, before);
    assert!(app.inbox.errors[0].contains("cancelled"));
}

fn drop_files(ctx: &Context, app: &mut App, dropped_files: Vec<DroppedFile>) {
    let input = RawInput {
        dropped_files,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.receive_files(ctx));
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.inbox.busy() {
        assert!(Instant::now() < deadline, "reader did not finish");
        std::thread::sleep(Duration::from_millis(5));
        let _ = ctx.run(RawInput::default(), |ctx| app.receive_files(ctx));
    }
}

#[test]
fn dropped_unreadable_scan_is_saved_and_available_for_review() {
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("unclear.png");
    image::GrayImage::from_pixel(310, 230, image::Luma([218]))
        .save(&path)
        .unwrap();
    drop_files(
        &ctx,
        &mut app,
        vec![DroppedFile {
            path: Some(path),
            ..Default::default()
        }],
    );
    assert!(app.inbox.errors.is_empty(), "{:?}", app.inbox.errors);
    assert_eq!(app.data.imports.pending.len(), 1);
    assert!(!app.output_ready());
    // Review must still work without the source file.
    temp.close().unwrap();
    let data = app.storage.load().unwrap().unwrap();
    let draft = &data.imports.pending[0];
    assert!(draft.rows.is_empty());
    assert!(
        screen::queue_summary(draft, &draft.review(&data))
            .contains("Page 1   ·   Select columns or enter orders")
    );
    assert_eq!(draft.pages[0].decode().unwrap().dimensions(), (310, 230));
}

#[test]
fn dropped_files_enter_review_and_block_output_until_applied() {
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    let path = std::env::temp_dir().join(format!("store-list-drop-{}.txt", std::process::id()));
    fs::File::create_new(&path).unwrap();
    fs::write(&path, "3 x Country sourdough\n1 x Rye loaf").unwrap();
    app.step = Step::Output;
    drop_files(
        &ctx,
        &mut app,
        vec![
            DroppedFile {
                path: Some(path.clone()),
                ..Default::default()
            },
            DroppedFile {
                path: None,
                ..Default::default()
            },
        ],
    );
    fs::remove_file(&path).unwrap();
    assert_eq!(app.inbox.errors.len(), 1);
    assert!(app.step == Step::Import);
    assert!(app.can_preview());
    assert!(!app.output_ready());
    assert!(app.data.orders.is_empty());
    assert_eq!(app.data.imports.pending.len(), 1);
    assert_eq!(app.storage.load().unwrap().unwrap(), app.data);
    app.data.imports.pending[0].store = Some(2);
    app.data.apply_import(0, false).unwrap();
    assert_eq!(app.data.order(2, 1).quantity, 3);
    assert!(app.output_ready());
}

#[test]
fn setup_requires_confirmation_and_preserves_work_in_progress() {
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    let batch = || {
        let mut other = sample::workspace();
        other.stores[0].name = "Different store".into();
        Batch {
            template: Some(other),
            ..Batch::default()
        }
    };
    app.accept(&ctx, batch());
    assert!(matches!(app.dialog, Some(Dialog::Setup(_))));
    assert!(app.data.orders.is_empty());
    app.dialog = None;
    let order = import::paste("2 x Rolls").unwrap();
    app.data.imports.queue("order.txt".into(), order).unwrap();
    let existing = app.data.clone();
    app.accept(&ctx, batch());
    assert!(app.dialog.is_none());
    assert_eq!(app.inbox.errors.len(), 1);
    assert_eq!(app.data, existing);
}

#[test]
fn a_template_that_differs_only_in_list_settings_needs_confirmation() {
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    let expected = app.data.clone();
    let mut template = expected.clone();
    template.lists[0].name = "New total".into();
    app.accept(
        &ctx,
        Batch {
            template: Some(template),
            ..Batch::default()
        },
    );
    assert!(matches!(app.dialog, Some(Dialog::Setup(_))));
    assert_eq!(app.data, expected);
}

#[test]
fn same_template_in_later_batch_preserves_matches_and_processes_only_orders() {
    use crate::import::{Choice, Match, Scope};
    let ctx = Context::default();
    let mut app = fixture(&ctx);
    let template = app.data.clone();
    let order = import::paste("2 x Bakery loaf (A1, box)").unwrap();
    app.data
        .imports
        .queue("first.txt".into(), order.clone())
        .unwrap();
    let draft = &mut app.data.imports.pending[0];
    draft.set_store(Some(1));
    draft.rows[0].choice = Choice::Product(2);
    draft.rows[0].scope = Some(Scope::All);
    app.data.apply_import(0, false).unwrap();
    let saved = app.data.clone();
    app.accept(
        &ctx,
        Batch {
            template: Some(template.clone()),
            ..Default::default()
        },
    );
    assert!(app.dialog.is_none());
    assert_eq!(app.data, saved);
    app.accept(
        &ctx,
        Batch {
            template: Some(template),
            orders: vec![("second.txt".into(), order)],
            ..Default::default()
        },
    );
    assert!(app.dialog.is_none() && app.inbox.errors.is_empty());
    assert_eq!(app.data.orders, saved.orders);
    let draft = &app.data.imports.pending[0];
    assert_eq!(draft.review(&app.data).matches, [Match::Saved(2)]);
    assert_eq!(app.storage.load().unwrap(), Some(app.data.clone()));
}

#[test]
fn queue_distinguishes_a_warning_from_a_ready_order_even_with_exact_names() {
    let mut app = fixture(&Context::default());
    let order = import::paste("For Monday delivery\n1 x Rye loaf\nFor Wednesday delivery").unwrap();
    app.data
        .imports
        .queue("Pasted email".into(), order)
        .unwrap();
    let summary = |data: &Workspace| {
        let draft = &data.imports.pending[0];
        screen::queue_summary(draft, &draft.review(data))
    };
    assert!(summary(&app.data).ends_with("Check warning"));
    app.data.imports.pending[0].checked = true;
    assert!(summary(&app.data).ends_with("Choose store"));
    app.data.imports.pending[0].set_store(Some(2));
    assert!(summary(&app.data).ends_with("Ready to apply"));
}
