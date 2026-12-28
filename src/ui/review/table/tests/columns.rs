use super::*;
use std::time::{Duration, Instant};

fn wait_for(ctx: &Context, app: &mut App, label: &str) -> FullOutput {
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let output = frame(ctx, app, vec![]);
        let seen = output
            .shapes
            .iter()
            .any(|item| matches!(&item.shape, Shape::Text(t) if t.galley.text() == label));
        if seen {
            return frame(ctx, app, vec![]);
        }
        assert!(Instant::now() < deadline, "Timed out waiting for {label}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn open(ctx: &Context, app: &mut App) -> Rect {
    click_label(ctx, app, "Review page 1");
    frame(ctx, app, vec![]);
    click_label(ctx, app, "Select columns");
    wait_for(ctx, app, "Scan again");
    ctx.read_response("column picker image".into())
        .unwrap()
        .rect
}

fn point(rect: Rect, x: f32, y: f32) -> Pos2 {
    rect.min + vec2(rect.width() * x / 640., rect.height() * y / 400.)
}

fn drag(ctx: &Context, app: &mut App, from: Pos2, to: Pos2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        ctx,
        app,
        vec![Event::PointerMoved(from), button(from, true)],
    );
    frame(ctx, app, vec![Event::PointerMoved(from.lerp(to, 0.5))]);
    frame(ctx, app, vec![Event::PointerMoved(to)]);
    frame(ctx, app, vec![button(to, false)]);
}

#[test]
fn clicking_columns_and_adjusting_the_preview_edits_only_on_use_scan() {
    let ctx = Context::default();
    let mut app = manual::manual_app(&ctx, false);
    app.data.imports.pending[0]
        .set_manual_item(0, &app.data.products[0], "6".into(), Some(true))
        .unwrap();
    let before = app.data.clone();
    let page = open(&ctx, &mut app);
    click(&ctx, &mut app, point(page, 110., 100.));
    click(&ctx, &mut app, point(page, 514., 100.));
    click_label(&ctx, &mut app, "Scan again");
    let output = wait_for(&ctx, &mut app, "Use scan");
    text_rect(&output, "1 marked   ·   0 unclear");
    assert_eq!(app.data, before);
    click_label(&ctx, &mut app, "Adjust columns");
    click_label(&ctx, &mut app, "Skip first row (headings)");
    click_label(&ctx, &mut app, "Scan again");
    wait_for(&ctx, &mut app, "Use scan");
    assert_eq!(app.data, before);
    click_label(&ctx, &mut app, "Use scan");
    assert!(app.dialog.is_none());
    let draft = &app.data.imports.pending[0];
    assert!(draft.pages[0].guided && !draft.checked);
    assert_eq!(draft.rows.len(), 8);
    assert_eq!(draft.rows[0].quantity, "1");
    assert_eq!(draft.rows[7], before.imports.pending[0].rows[0]);
    assert_eq!(app.storage.load().unwrap(), Some(app.data.clone()));
}

#[test]
fn leaving_a_successful_preview_keeps_the_mixed_file_and_manual_edits() {
    let ctx = Context::default();
    let mut app = manual::manual_app(&ctx, true);
    click_label(&ctx, &mut app, "Review page 2");
    frame(&ctx, &mut app, vec![]);
    let field = ctx
        .read_response(crate::ui::review::manual::field_id(0, 1, 1))
        .unwrap()
        .rect;
    click(&ctx, &mut app, field.center());
    frame(&ctx, &mut app, vec![Event::Text("6".into())]);
    let before = app.data.clone();
    assert_eq!(before.imports.pending[0].rows.last().unwrap().quantity, "6");
    click_label(&ctx, &mut app, "Select columns");
    wait_for(&ctx, &mut app, "Scan again");
    let page = ctx
        .read_response("column picker image".into())
        .unwrap()
        .rect;
    click(&ctx, &mut app, point(page, 110., 100.));
    click(&ctx, &mut app, point(page, 514., 100.));
    click_label(&ctx, &mut app, "Scan again");
    let output = wait_for(&ctx, &mut app, "Use scan");
    text_rect(&output, "Your manual entries stay. Check for duplicates.");
    click_label(&ctx, &mut app, "Back to entry");
    text_rect(&frame(&ctx, &mut app, vec![]), "Manual entry");
    click_label(&ctx, &mut app, "Close");
    assert!(app.dialog.is_none());
    assert_eq!(app.data, before);
    assert_eq!(app.storage.load().unwrap(), Some(before));
}

#[test]
fn bad_selection_and_back_to_entry_leave_the_page_untouched() {
    let ctx = Context::default();
    let mut app = manual::manual_app(&ctx, false);
    let before = app.data.clone();
    let page = open(&ctx, &mut app);
    click(&ctx, &mut app, point(page, 110., 90.));
    click(&ctx, &mut app, point(page, 150., 90.));
    let output = frame(&ctx, &mut app, vec![]);
    text_rect(&output, "These columns overlap. Choose a separate column.");
    click(&ctx, &mut app, point(page, 385., 90.));
    click_label(&ctx, &mut app, "Scan again");
    wait_for(
        &ctx,
        &mut app,
        "No marks found in Order. Check the selected columns and row count.",
    );
    click_label(&ctx, &mut app, "Back to entry");
    text_rect(&frame(&ctx, &mut app, vec![]), "No orders on this page");
    assert_eq!(app.data, before);
}

#[test]
fn dragging_on_a_page_without_grid_lines_and_entering_the_row_count() {
    let ctx = Context::default();
    let mut app = manual::manual_app(&ctx, false);
    let mut image = image::GrayImage::from_pixel(640, 400, image::Luma([255]));
    for y in 127..155 {
        for x in 514..519 {
            image.put_pixel(x, y, image::Luma([0]));
        }
    }
    let mut page = import::scan::tests::page(&image);
    page.manual_reason = Some("No grid".into());
    app.data.imports.pending[0].pages[0] = page;
    let page = open(&ctx, &mut app);
    drag(
        &ctx,
        &mut app,
        point(page, 250., 280.),
        point(page, 25., 80.),
    );
    drag(
        &ctx,
        &mut app,
        point(page, 460., 90.),
        point(page, 590., 150.),
    );
    let field = ctx
        .read_response(egui::Id::new(("selected row count", 0usize)))
        .unwrap();
    click(&ctx, &mut app, field.rect.center());
    frame(&ctx, &mut app, vec![Event::Text("5".into())]);
    click_label(&ctx, &mut app, "Scan again");
    wait_for(&ctx, &mut app, "Use scan");
    click_label(&ctx, &mut app, "Use scan");
    let draft = &app.data.imports.pending[0];
    assert_eq!(draft.rows.len(), 5);
    assert_eq!(draft.rows[1].quantity, "1");
    assert_eq!(draft.source_count(), 1);
    assert_eq!(app.storage.load().unwrap(), Some(app.data.clone()));
}

#[test]
fn rotated_page_with_two_groups_keeps_the_top_row_and_ignores_unselected_marks() {
    let ctx = Context::default();
    let mut app = manual::manual_app(&ctx, false);
    let mut image = image::GrayImage::from_pixel(640, 400, image::Luma([255]));
    let mut ink = |x, y, w, h| {
        for j in y..y + h {
            for i in x..x + w {
                image.put_pixel(i, j, image::Luma([0]));
            }
        }
    };
    for x in [30, 180, 240, 320, 470, 530, 610] {
        ink(x, 40, 2, 322);
    }
    for i in 0..=8 {
        ink(30, 40 + 40 * i, 582, 2);
    }
    ink(280, 47, 5, 28); // first order, no heading
    ink(574, 327, 5, 28); // last order
    ink(500, 167, 5, 28); // Need only
    let mut page = import::scan::tests::page(&image::imageops::rotate90(&image));
    page.manual_reason = Some("No headings".into());
    app.data.imports.pending[0].pages[0] = page;
    open(&ctx, &mut app);
    click_label(&ctx, &mut app, "Rotate left");
    wait_for(&ctx, &mut app, "Scan again");
    click_label(&ctx, &mut app, "+");
    frame(&ctx, &mut app, vec![]);
    let page = ctx
        .read_response("column picker image".into())
        .unwrap()
        .rect;
    click(&ctx, &mut app, point(page, 100., 60.));
    click(&ctx, &mut app, point(page, 280., 60.));
    click_label(&ctx, &mut app, "Special");
    click(&ctx, &mut app, point(page, 210., 60.));
    click_label(&ctx, &mut app, "Fit page");
    click_label(&ctx, &mut app, "+ Group");
    let fitted = ctx
        .read_response("column picker image".into())
        .unwrap()
        .rect;
    assert!(fitted.width() < page.width());
    click(&ctx, &mut app, point(fitted, 395., 260.));
    click(&ctx, &mut app, point(fitted, 575., 260.));
    click_label(&ctx, &mut app, "Scan again");
    let output = wait_for(&ctx, &mut app, "Use scan");
    text_rect(&output, "2 marked   ·   0 unclear");
    click_label(&ctx, &mut app, "Use scan");
    let draft = &app.data.imports.pending[0];
    assert_eq!(draft.rows.len(), 16);
    assert_eq!(draft.rows[0].quantity, "1");
    assert_eq!(draft.rows[15].quantity, "1");
    assert!(
        draft.rows[0]
            .source
            .scan
            .as_ref()
            .unwrap()
            .special
            .is_some()
    );
    assert!(
        draft.rows[15]
            .source
            .scan
            .as_ref()
            .unwrap()
            .special
            .is_none()
    );
    assert!(draft.rows[1..15].iter().all(|r| r.choice == Choice::Skip));
    click_label(&ctx, &mut app, "View source");
    frame(&ctx, &mut app, vec![]);
    let output = frame(&ctx, &mut app, vec![]);
    text_rect(
        &output,
        "Click any outlined Order cell to review it. Grey cells are skipped.",
    );
}
