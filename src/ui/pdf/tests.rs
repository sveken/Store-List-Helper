use super::*;
use crate::{
    sample,
    storage::Storage,
    ui::{App, Dialog, Step, test_support::*},
};
use eframe::egui::{RawInput, ViewportEvent, ViewportId};
use std::path::Path;

type Sender = mpsc::Sender<Result<Option<Vec<u8>>, String>>;

fn waiting(ctx: &Context) -> (App, Sender) {
    let storage = Storage::open(Path::new(":memory:")).unwrap();
    let mut app = App::new(ctx, sample::workspace(), storage);
    app.step = Step::Output;
    let (sender, result) = mpsc::channel();
    app.dialog = Some(Dialog::Pdf(PdfExport {
        result,
        cancel: Arc::default(),
        deadline: Instant::now() + Duration::from_secs(90),
        closing: false,
        email_delivery: Some("Morning".into()),
        fallback: None,
    }));
    frame(ctx, &mut app, vec![]);
    (app, sender)
}

fn job(app: &mut App) -> &mut PdfExport {
    let Some(Dialog::Pdf(job)) = &mut app.dialog else {
        panic!("Expected a pending PDF");
    };
    job
}

#[test]
fn cancel_waits_for_cleanup_and_discards_a_racing_pdf() {
    let ctx = Context::default();
    let (mut app, sender) = waiting(&ctx);
    click_label(&ctx, &mut app, "Cancel");
    assert!(job(&mut app).cancel.load(Ordering::Relaxed));
    sender.send(Ok(Some(vec![1, 2, 3]))).unwrap();
    frame(&ctx, &mut app, vec![]);
    assert!(app.dialog.is_none());
    assert_eq!(app.output_result, Some(Ok("PDF export cancelled".into())));
}

#[test]
fn closing_the_app_waits_for_the_worker_to_release_the_temporary_file() {
    let ctx = Context::default();
    let (mut app, sender) = waiting(&ctx);
    let mut input = RawInput::default();
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .events
        .push(ViewportEvent::Close);
    let output = ctx.run(input, |ctx| {
        eframe::App::update(&mut app, ctx, &mut eframe::Frame::_new_kittest());
    });
    assert!(
        output.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::CancelClose)
    );
    assert!(job(&mut app).cancel.load(Ordering::Relaxed));
    sender.send(Ok(None)).unwrap();
    let output = frame(&ctx, &mut app, vec![]);
    assert!(
        output.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::Close)
    );
    assert!(app.dialog.is_none());
}

#[test]
fn a_stalled_worker_cannot_open_mail_after_the_timeout() {
    let ctx = Context::default();
    let (mut app, sender) = waiting(&ctx);
    let cancel = job(&mut app).cancel.clone();
    job(&mut app).deadline = Instant::now();
    frame(&ctx, &mut app, vec![]);
    assert!(cancel.load(Ordering::Relaxed));
    assert!(sender.send(Ok(Some(vec![1]))).is_err());
    assert!(app.dialog.is_none());
    assert!(matches!(app.output_result, Some(Err(e)) if e.contains("timed out")));
}

#[test]
fn missing_desktop_mail_offers_the_same_pdf_without_reprinting() {
    let ctx = Context::default();
    let (mut app, sender) = waiting(&ctx);
    // A headless eframe window has no native handle, so it cannot call MAPI.
    sender.send(Ok(Some(vec![1, 2, 3]))).unwrap();
    frame(&ctx, &mut app, vec![]);
    let (_, bytes) = job(&mut app).fallback.as_ref().unwrap();
    assert_eq!(bytes, &[1, 2, 3]);
    frame(&ctx, &mut app, vec![]);
    let output = frame(&ctx, &mut app, vec![]);
    text_rect(&output, "Save PDF…");
    click_label(&ctx, &mut app, "Cancel");
    assert!(app.dialog.is_none());
    assert!(matches!(app.output_result, Some(Err(_))));
}
