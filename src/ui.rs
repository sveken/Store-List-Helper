mod catalogue;
mod day;
mod dialogs;
mod editor;
mod history;
mod intake;
mod output;
mod preview;
mod quantity;
mod review;
mod theme;
mod updates;

use eframe::egui::{
    self, Align, Button, Color32, Context, Frame, Layout, Margin, Stroke, Ui, ViewportCommand, vec2,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::{model::Workspace, storage::Storage, winprint};
use catalogue::Catalogue;
use day::NewDay;
use dialogs::PrintSelection;
use editor::Editor;
use history::History;
use intake::{Batch, Inbox, PasteOrder};
use preview::Preview;
use review::{Picker, ReviewUi};
use theme::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Import,
    Review,
    Output,
}

enum Dialog {
    Catalogue(Catalogue),
    History(History),
    NewDay(NewDay),
    Paste(PasteOrder),
    Setup(Batch),
    Remove(usize),
    Pick(Picker),
    Scan(review::Viewer),
    Replace(usize),
    Preview,
    Print(PrintSelection),
    Updates,
    Discard,
}

pub struct App {
    data: Workspace,
    storage: Storage,
    step: Step,
    inbox: Inbox,
    review: ReviewUi,
    editor: Editor,
    preview: Preview,
    dialog: Option<Dialog>,
    save_error: Option<String>,
    output_result: Option<Result<String, String>>,
    archive_reason: Option<&'static str>,
    discard_on_close: bool,
    updates: Option<crate::update::Updater>,
}

impl App {
    pub fn new(ctx: &Context, data: Workspace, storage: Storage) -> Self {
        configure(ctx);
        let (layouts, output_result) = match storage.load_layouts() {
            Ok(layouts) => (layouts, None),
            Err(error) => (
                Default::default(),
                Some(Err(format!(
                    "Using default print layouts. Could not load settings. {error}"
                ))),
            ),
        };
        Self {
            preview: Preview::new(&data, layouts),
            data,
            storage,
            step: Step::Import,
            inbox: Inbox::default(),
            review: ReviewUi::default(),
            editor: Editor::default(),
            dialog: None,
            save_error: None,
            output_result,
            archive_reason: None,
            discard_on_close: false,
            updates: None,
        }
    }

    fn save(&mut self, ctx: &Context) {
        self.save_error = match self.archive_reason {
            Some(reason) => self.storage.save_archived(&self.data, reason).err(),
            None => self.storage.save(&self.data).err(),
        };
        if self.save_error.is_none() {
            self.archive_reason = None;
        }
        self.output_result = None;
        self.preview.refresh(&self.data);
        ctx.request_repaint();
    }

    fn can_preview(&self) -> bool {
        !self.data.stores.is_empty()
            && !self.data.products.is_empty()
            && self.save_error.is_none()
            && !self.inbox.busy()
    }

    fn output_ready(&self) -> bool {
        self.can_preview()
            && self.data.imports.pending.is_empty()
            && (!self.data.orders.is_empty() || !self.preview.options().filtered())
    }

    fn header(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("header")
            .frame(
                Frame::new()
                    .fill(NAVY)
                    .inner_margin(Margin::symmetric(20, 13)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    logo(ui);
                    ui.label(strong("Store List Helper", 19.0).color(WHITE));
                    ui.add_space((ui.available_width() * 0.07 - 33.0).clamp(0.0, 55.0));
                    for (step, label) in [
                        (Step::Import, "1   Import"),
                        (Step::Review, "2   Scan & fix"),
                        (Step::Output, "3   Print & output"),
                    ] {
                        let selected = self.step == step;
                        let enabled = match step {
                            Step::Import => true,
                            Step::Review => !self.inbox.busy(),
                            Step::Output => self.can_preview(),
                        };
                        let button = Button::new(strong(label, 14.5).color(if selected {
                            NAVY
                        } else {
                            WHITE
                        }))
                        .fill(if selected {
                            Color32::from_rgb(124, 225, 205)
                        } else {
                            NAVY
                        })
                        .stroke(Stroke::NONE)
                        .min_size(vec2(0.0, 36.0));
                        if ui
                            .add_enabled(enabled, button)
                            .on_disabled_hover_text(
                                "Finish importing and set up a catalogue to preview lists.",
                            )
                            .clicked()
                        {
                            self.step = step;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let action = |text| {
                            Button::new(strong(text, 14.0).color(WHITE))
                                .fill(NAVY)
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(89, 115, 135)))
                                .min_size(vec2(81.0, 35.0))
                        };
                        let free = self.save_error.is_none() && !self.inbox.busy();
                        if ui
                            .add_enabled(free, action("New day"))
                            .on_hover_text("Save this day in History and return to Import.")
                            .clicked()
                        {
                            self.dialog = Some(Dialog::NewDay(NewDay::new(&self.storage)));
                        }
                        if ui.add_enabled(free, action("Catalogue")).clicked() {
                            self.dialog = Some(Dialog::Catalogue(Catalogue::new(&self.data)));
                        }
                        if ui
                            .add_enabled(free, action("History"))
                            .on_hover_text("Saved orders, backups and recovery")
                            .clicked()
                        {
                            self.dialog = Some(Dialog::History(History::default()));
                        }
                    });
                });
            });
    }

    fn status(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("status")
            .frame(
                Frame::new()
                    .fill(WHITE)
                    .inner_margin(Margin::symmetric(22, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(error) = &self.save_error {
                        if ui.button("Retry save").clicked() {
                            self.save(ctx);
                            return;
                        }
                        ui.colored_label(ERROR, format!("Not saved. {error}"));
                        return;
                    }
                    match &self.output_result {
                        Some(result) => {
                            let (message, color) = match result {
                                Ok(message) => (message, TEAL),
                                Err(error) => (error, ERROR),
                            };
                            ui.add_sized(
                                vec2((ui.available_width() - 365.).max(120.), 25.),
                                egui::Label::new(strong(message, 13.).color(color)).truncate(),
                            )
                            .on_hover_text(message);
                        }
                        None => {
                            ui.label(strong("Saved locally", 13.0).color(TEAL));
                            ui.label(caption("data / workspace.db"));
                            if self.data.sample {
                                ui.label(strong("Sample data", 13.0).color(ERROR));
                            }
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.version_button(ui);
                        ui.label(caption(format!(
                            "{} stores    ·    {} products",
                            self.data.stores.len(),
                            self.data.products.len()
                        )));
                    });
                });
            });
    }

    fn content(&mut self, ctx: &Context, frame: &eframe::Frame) {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(CANVAS).inner_margin(18))
            .show(ctx, |ui| match self.step {
                Step::Import => self.import_screen(ui, frame),
                Step::Review if !self.data.imports.pending.is_empty() => self.review_screen(ui),
                Step::Review => self.manual_screen(ui),
                Step::Output => self.output_screen(ui, frame),
            });
    }

    fn dialog(&mut self, ctx: &Context, frame: &eframe::Frame) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let (close, changed) = match &mut dialog {
            Dialog::Updates => (self.update_dialog(ctx), false),
            Dialog::History(history) => {
                let (close, restored) = history.show(
                    ctx,
                    &mut self.storage,
                    &mut self.data,
                    &self.preview.options().layouts,
                );
                if restored {
                    self.return_to_import("Order restored locally");
                }
                if let Some(print) = history.print.take() {
                    self.dialog = Some(Dialog::Print(print));
                }
                (close, false)
            }
            Dialog::Catalogue(catalogue) => {
                let result = catalogue.show(ctx, &mut self.data);
                if result.1 {
                    if !self.data.sample {
                        self.archive_reason = Some("Before catalogue edits");
                    }
                    self.editor = Editor::default();
                    if !self.can_preview() && self.step == Step::Output {
                        self.step = Step::Import;
                    }
                }
                result
            }
            Dialog::NewDay(day) => (day.show(ctx, self), false),
            Dialog::Setup(batch) => self.confirm_setup(ctx, batch),
            Dialog::Paste(paste) => (self.paste_dialog(ctx, paste), false),
            Dialog::Remove(index) => self.confirm_remove(ctx, *index),
            Dialog::Pick(picker) => picker.show(ctx, &mut self.data, &mut self.review),
            Dialog::Scan(view) => {
                let draft = &self.data.imports.pending[self.review.selected()];
                (view.show(ctx, draft, &mut self.review), false)
            }
            Dialog::Replace(index) => self.confirm_replace(ctx, *index),
            Dialog::Preview => (self.preview.enlarged(ctx, &self.data), false),
            Dialog::Print(selection) => {
                let (close, pages) = selection.show(ctx);
                if !pages.is_empty() {
                    self.output_result = Some(
                        window_handle(frame)
                            .and_then(|hwnd| winprint::print(hwnd, &pages))
                            .map(|printed| {
                                if printed {
                                    "Sent to the Windows print queue".into()
                                } else {
                                    "Printing cancelled".into()
                                }
                            }),
                    );
                }
                (close, false)
            }
            Dialog::Discard => {
                let (close, discard) = dialogs::confirm_discard(ctx);
                if discard {
                    self.discard_on_close = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                (close, false)
            }
        };
        if !close {
            self.dialog = Some(dialog);
        } else {
            ctx.request_repaint();
        }
        if changed {
            self.save(ctx);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        if self.poll_updates(ctx) {
            return;
        }
        if ctx.input(|i| i.viewport().close_requested())
            && self.save_error.is_some()
            && !self.discard_on_close
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Discard);
        }
        if self.dialog.is_none() {
            self.receive_files(ctx);
            self.receive_paste(ctx);
            if self.dialog.is_none()
                && self.save_error.is_none()
                && !self.inbox.busy()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::O))
            {
                self.browse(ctx, frame);
            }
            if self.dialog.is_none()
                && self.output_ready()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::P))
            {
                self.step = Step::Output;
                self.dialog = Some(Dialog::Print(PrintSelection::new(
                    &self.data,
                    self.preview.options(),
                )));
            }
        }
        self.header(ctx);
        self.status(ctx);
        self.content(ctx, frame);
        self.dialog(ctx, frame);
    }
}

fn window_handle(frame: &eframe::Frame) -> Result<isize, String> {
    let handle = frame
        .window_handle()
        .map_err(|e| format!("Cannot access the app window. {e}"))?;
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return Err("This build requires Windows.".to_owned());
    };
    Ok(window.hwnd.get())
}

fn panel(ui: &mut Ui, width: f32, height: f32, draw: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(width, height), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        card().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            draw(ui);
        });
    });
}

fn logo(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(32.0, 36.0), egui::Sense::hover());
    let rect = rect.shrink2(vec2(0.0, 2.0));
    ui.painter()
        .rect_filled(rect, 8, Color32::from_rgb(124, 225, 205));
    for offset in [9.0, 16.0, 23.0] {
        let point = rect.min + vec2(8.0, offset);
        ui.painter().circle_filled(point, 1.6, NAVY);
        ui.painter().line_segment(
            [point + vec2(5.0, 0.0), point + vec2(16.0, 0.0)],
            (2.0, NAVY),
        );
    }
}

pub fn icon() -> egui::IconData {
    let mut rgba = Vec::new();
    for y in 0..32 {
        for x in 0..32 {
            let mark = matches!(y, 8..=10 | 15..=17 | 22..=24) && matches!(x, 7..=9 | 13..=25);
            rgba.extend_from_slice(
                &if mark {
                    NAVY
                } else {
                    Color32::from_rgb(124, 225, 205)
                }
                .to_array(),
            );
        }
    }
    egui::IconData {
        rgba,
        width: 32,
        height: 32,
    }
}
