use super::{
    App, Destination, Dialog, PrintSelection, Step, panel, pdf::PdfExport, theme::*, window_handle,
};
use crate::{export, winprint};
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
                ui.horizontal(|ui| {
                    ui.heading("Print & output");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Back to orders").clicked() {
                            self.step = Step::Review;
                        }
                    });
                });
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
                self.totals(ui, if pending > 0 { 137. } else { 99. });
                if pending > 0 {
                    ui.label(strong(format!(
                        "Preview only · {pending} awaiting review. Only applied orders are shown."
                    ), 14.0).color(ERROR));
                }
                ui.separator();
                self.output_actions(ui, frame);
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
                        Ok(()) => Ok(format!(
                            "{} print layout saved",
                            self.data.list(list).unwrap().name
                        )),
                        Err(error) => {
                            self.preview.restore_layout(previous, &self.data);
                            Err(format!(
                                "Layout change undone. Could not save settings. {error}"
                            ))
                        }
                    });
                    ui.ctx().request_repaint();
                }
            });
        });
    }

    fn output_actions(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let ready = self.output_ready();
        let size = vec2(
            (ui.available_width() - ui.spacing().item_spacing.x) / 2.,
            34.,
        );
        let button = |ui: &mut Ui, button: egui::Button<'_>, hint: &str| {
            ui.add_enabled(ready, button.min_size(size))
                .on_hover_text(hint)
                .on_disabled_hover_text(
                    "Finish Scan & fix and check your filters before printing or exporting.",
                )
                .clicked()
        };
        let mut destination = None;
        ui.horizontal(|ui| {
            if button(
                ui,
                egui::Button::new("Export Excel…"),
                "Save a workbook with store tabs and the visible lists. Layouts and filters apply.",
            ) {
                self.output_result = Some(
                    window_handle(frame)
                        .and_then(|owner| {
                            export::save_excel_as(owner, &self.data, self.preview.options())
                        })
                        .map(|path| match path {
                            Some(path) => format!("Excel workbook saved to {}", path.display()),
                            None => "Export cancelled".into(),
                        }),
                );
                ui.ctx().request_repaint();
            }
            if button(
                ui,
                egui::Button::new("Export PDF…"),
                "Choose lists to save in one A4 PDF.",
            ) {
                destination = Some(Destination::Pdf);
            }
        });
        ui.horizontal(|ui| {
            if button(
                ui,
                egui::Button::new("Email PDF…"),
                "Choose lists to attach to a new email in your desktop mail app.",
            ) {
                destination = Some(Destination::Email);
            }
            if button(
                ui,
                primary("Print lists…"),
                "Choose lists and a printer (Ctrl+P).",
            ) {
                destination = Some(Destination::Printer);
            }
        });
        if let Some(destination) = destination {
            self.dialog = Some(Dialog::Print(PrintSelection::new(
                &self.data,
                self.preview.options(),
                destination,
            )));
        }
    }

    pub(super) fn choose_output(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        selection: &mut PrintSelection,
    ) -> bool {
        let (close, pages) = selection.show(ctx);
        if pages.is_empty() {
            return close;
        }
        if selection.destination == Destination::Printer {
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
        } else {
            let email =
                (selection.destination == Destination::Email).then(|| selection.delivery.clone());
            match PdfExport::start(pages, email) {
                Ok(job) => self.dialog = Some(Dialog::Pdf(job)),
                Err(error) => self.output_result = Some(Err(error)),
            }
        }
        true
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
