use super::{App, Dialog, PrintSelection, Step, panel, theme::*, window_handle};
use crate::export;
use eframe::egui::{self, Align, Layout, ScrollArea, TextEdit, Ui, vec2};

impl App {
    pub(super) fn manual_screen(&mut self, ui: &mut Ui) {
        let size = ui.available_size();
        let left = (size.x * 0.62).max(502.0);
        ui.spacing_mut().item_spacing.x = 16.0;
        ui.horizontal_top(|ui| {
            panel(ui, left, size.y, |ui| {
                if self.editor.show(ui, &mut self.data) {
                    self.save(ui.ctx());
                }
            });
            panel(ui, size.x - left - 16.0, size.y, |ui| {
                ui.heading("Current order");
                ui.label(caption("Choose any store to adjust its quantities."));
                self.totals(ui, 63.0);
                ui.horizontal(|ui| {
                    if ui.button("Add files").clicked() {
                        self.step = Step::Import;
                    }
                    if ui
                        .add_enabled(self.can_preview(), primary("Print & output"))
                        .clicked()
                    {
                        self.step = Step::Output;
                    }
                });
            });
        });
    }

    pub(super) fn output_screen(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let size = ui.available_size();
        let left = (size.x * 0.42).max(365.0);
        ui.spacing_mut().item_spacing.x = 16.0;
        ui.horizontal_top(|ui| {
            panel(ui, left, size.y, |ui| {
                ui.heading("Print & output");
                let pending = self.data.imports.pending.len();
                ui.horizontal(|ui| {
                    ui.label(caption("Delivery"));
                    if ui
                        .add_enabled(
                            pending == 0,
                            TextEdit::singleline(&mut self.data.delivery)
                                .char_limit(48)
                                .hint_text("Date or run name")
                                .desired_width(ui.available_width() - 12.0),
                        )
                        .changed()
                    {
                        self.save(ui.ctx());
                    }
                });
                self.totals(ui, 125.0);
                if pending > 0 {
                    ui.label(strong(format!(
                        "Preview only · {pending} awaiting review. Only applied orders are shown."
                    ), 14.0).color(ERROR));
                } else {
                    ui.label(caption(
                        "For a PDF, choose Microsoft Print to PDF in the Windows printer dialog.",
                    ));
                }
                ui.add_space(4.0);
                let options = self.preview.options();
                let ready = self.output_ready();
                ui.horizontal(|ui| {
                    if ui.button("Back").on_hover_text("Back to orders").clicked() {
                        self.step = Step::Review;
                    }
                    if ui
                        .add_enabled(ready, egui::Button::new("Export Excel…"))
                        .on_hover_text("Save a workbook with store tabs and the visible lists. Layouts and filters apply.")
                        .on_disabled_hover_text("Finish Scan & fix and check your filters before exporting.")
                        .clicked()
                    {
                        self.output_result = Some(window_handle(frame)
                            .and_then(|owner| export::save_as(owner, &self.data, options))
                            .map(|path| match path {
                                Some(path) => format!("Excel workbook saved to {}", path.display()),
                                None => "Export cancelled".into(),
                            }));
                        ui.ctx().request_repaint();
                    }
                    if ui
                        .add_enabled(ready, primary("Print lists…"))
                        .on_hover_text("Ctrl+P")
                        .on_disabled_hover_text("Finish Scan & fix and check your filters before printing.")
                        .clicked()
                    {
                        self.dialog = Some(Dialog::Print(PrintSelection::new(&self.data, options)));
                    }
                });
            });
            panel(ui, size.x - left - 16.0, size.y, |ui| {
                let (expand, previous_layout) = self.preview.show(ui, &self.data);
                if expand {
                    self.dialog = Some(Dialog::Preview);
                }
                if let Some(previous) = previous_layout {
                    let list = self.preview.list();
                    let layout = self.preview.options().layouts.get(list);
                    self.output_result = Some(match self.storage.save_layout(list, layout) {
                        Ok(()) => Ok(format!("{} print layout saved", self.data.list(list).unwrap().name)),
                        Err(error) => {
                            self.preview.restore_layout(previous, &self.data);
                            Err(format!("Layout change undone. Could not save settings. {error}"))
                        }
                    });
                    ui.ctx().request_repaint();
                }
            });
        });
    }

    fn totals(&mut self, ui: &mut Ui, reserve: f32) {
        let total = self
            .data
            .orders
            .values()
            .map(|o| u64::from(o.quantity))
            .sum::<u64>();
        let special = self
            .data
            .orders
            .values()
            .filter(|o| o.special)
            .map(|o| u64::from(o.quantity))
            .sum::<u64>();
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(TINT)
            .inner_margin(13)
            .corner_radius(7)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(strong(pack_count(total), 23.0).color(TEAL));
                ui.label(caption(format!(
                    "{} regular    /    {special} on special",
                    total - special
                )));
            });
        ui.add_space(3.0);
        ui.label(strong("Orders by store", 16.0));
        ScrollArea::vertical()
            .id_salt("store totals")
            .max_height((ui.available_height() - reserve).max(65.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for store in &self.data.stores {
                    let count = self
                        .data
                        .orders
                        .iter()
                        .filter(|((id, _), _)| *id == store.id)
                        .map(|(_, o)| u64::from(o.quantity))
                        .sum::<u64>();
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 125.0).max(90.0);
                        if ui
                            .add_enabled(
                                self.data.imports.pending.is_empty(),
                                egui::Button::new(&store.name)
                                    .min_size(vec2(width, 31.0))
                                    .truncate(),
                            )
                            .on_hover_text(format!("Edit {}", store.name))
                            .clicked()
                        {
                            self.editor.select_store(store.id);
                            self.step = Step::Review;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if count == 0 {
                                ui.label(caption("No order"));
                            } else {
                                ui.label(strong(pack_count(count), 14.0));
                            }
                        });
                    });
                }
            });
    }
}
