use crate::import::{Draft, Review};
use crate::ui::{App, Catalogue, Dialog, Step, panel, theme::*};
use eframe::egui::{self, Align, Button, Frame, Layout, ScrollArea, Stroke, Ui, vec2};

impl App {
    pub(in crate::ui) fn import_screen(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let busy = self.inbox.busy();
        let free = !busy && self.save_error.is_none();
        let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
        if !self.inbox.errors.is_empty() && import_errors(ui, &self.inbox.errors) {
            self.inbox.errors.clear();
        }
        let height = ui.available_height();
        let compact = height < 530.0;
        let width = ui.available_width();
        let sidebar = (width * 0.30).clamp(263.0, 375.0);
        ui.spacing_mut().item_spacing.x = 16.0;
        ui.horizontal_top(|ui| {
            panel(ui, width - sidebar - 16.0, height, |ui| {
                self.import_menu(ui, frame, free);
                self.drop_zone(ui, frame, hovering, compact);
                if !compact {
                    ui.add_space(7.0);
                }
                self.pending_files(ui, free);
            });
            panel(ui, sidebar, height, |ui| {
                self.catalogue_summary(ui, frame, free)
            });
        });
    }

    fn import_menu(&mut self, ui: &mut Ui, frame: &eframe::Frame, free: bool) {
        ui.horizontal(|ui| {
            ui.heading("Import orders");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(free, |ui| {
                    ui.menu_button("Import…", |ui| {
                        if ui.button("Open files…      Ctrl+O").clicked() {
                            ui.close();
                            self.browse(ui.ctx(), frame);
                        }
                        if ui.button("Paste email text…      Ctrl+V").clicked() {
                            ui.close();
                            self.open_paste(String::new());
                        }
                    });
                });
                if !self.data.sample && !self.data.delivery.is_empty() {
                    ui.add(
                        egui::Label::new(strong(&self.data.delivery, 15.).color(TEAL)).truncate(),
                    )
                    .on_hover_text(format!(
                        "Delivery for this day: {}. Edit in Scan & fix.",
                        self.data.delivery
                    ));
                }
            });
        });
    }

    fn drop_zone(&mut self, ui: &mut Ui, frame: &eframe::Frame, hovering: bool, compact: bool) {
        let busy = self.inbox.busy();
        let free = !busy && self.save_error.is_none();
        Frame::new()
            .fill(if hovering { TINT } else { CANVAS })
            .corner_radius(8)
            .stroke(Stroke::new(1.0_f32, if hovering { TEAL } else { LINE }))
            .inner_margin(if compact { 9 } else { 21 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    if busy {
                        ui.spinner();
                        let cancelled = self
                            .inbox
                            .cancelled
                            .load(std::sync::atomic::Ordering::Relaxed);
                        ui.label(strong(
                            if cancelled {
                                "Cancelling…"
                            } else {
                                &self.inbox.progress
                            },
                            19.0,
                        ));
                        if ui
                            .add_enabled(!cancelled, Button::new("Cancel import"))
                            .clicked()
                        {
                            self.inbox
                                .cancelled
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    } else {
                        if !compact {
                            upload_icon(ui);
                        }
                        ui.label(strong(
                            if hovering {
                                "Release to import"
                            } else {
                                "Drop files here or paste an email with Ctrl+V"
                            },
                            19.0,
                        ));
                        ui.label(caption(
                            "Excel   ·   Email (.eml)   ·   Text   ·   PDF   ·   PNG / JPEG scans",
                        ));
                        ui.horizontal(|ui| {
                            ui.add_space((ui.available_width() - 265.0).max(0.0) / 2.0);
                            if ui.add_enabled(free, primary("Browse files…")).clicked() {
                                self.browse(ui.ctx(), frame);
                            }
                            if ui
                                .add_enabled(free, Button::new("Paste email text…"))
                                .clicked()
                            {
                                self.open_paste(String::new());
                            }
                        });
                    }
                });
            });
    }

    fn pending_files(&mut self, ui: &mut Ui, free: bool) {
        let pending = &self.data.imports.pending;
        ui.label(strong(
            format!("Waiting for review  ({})", pending.len()),
            16.0,
        ));
        let mut open = None;
        ScrollArea::vertical()
            .id_salt("queue")
            .max_height((ui.available_height() - 55.0).max(48.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if pending.is_empty() {
                    ui.label(caption(
                        "Add one order per store, or start with manual entry.",
                    ));
                }
                for (i, draft) in pending.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - 192.0).max(110.0);
                            ui.allocate_ui_with_layout(
                                vec2(width, 45.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    let name =
                                        egui::Label::new(strong(&draft.filename, 15.0)).truncate();
                                    ui.add(name).on_hover_text(&draft.filename);
                                    let stats = queue_summary(draft, &draft.review(&self.data));
                                    ui.add(egui::Label::new(caption(&stats)).truncate())
                                        .on_hover_text(stats);
                                },
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add_enabled(free, Button::new("Remove")).clicked() {
                                    self.dialog = Some(Dialog::Remove(i));
                                }
                                if ui.add_enabled(free, Button::new("Review")).clicked() {
                                    open = Some(i);
                                }
                            });
                        });
                        ui.separator();
                    });
                }
            });
        ui.horizontal(|ui| {
            if pending.is_empty() {
                let label = if self.data.orders.is_empty() {
                    "Enter manually"
                } else {
                    "Edit current order"
                };
                if ui.add_enabled(free, primary(label)).clicked() {
                    self.step = Step::Review;
                }
                if !self.data.orders.is_empty()
                    && ui
                        .add_enabled(free, Button::new("Print & output"))
                        .clicked()
                {
                    self.step = Step::Output;
                }
            } else if ui
                .add_enabled(free, primary("Continue to scan & fix"))
                .clicked()
            {
                self.step = Step::Review;
            }
        });
        if let Some(i) = open {
            self.review.select(i);
            self.step = Step::Review;
        }
    }

    fn catalogue_summary(&mut self, ui: &mut Ui, frame: &eframe::Frame, free: bool) {
        ui.heading("Local catalogue");
        let configured =
            !self.data.sample && !self.data.stores.is_empty() && !self.data.products.is_empty();
        if self.data.sample {
            ui.label(strong("Using sample data", 14.0).color(ERROR));
            ui.label("Open your Excel template to set up your stores, products and lists.");
        } else if configured {
            ui.label(caption("Saved locally. No template needed for new orders.").color(TEAL));
        } else {
            ui.label(caption(
                "Add stores and products or set up once from Excel.",
            ));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(strong(format!("Lists  ({})", self.data.lists.len()), 16.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(free, Button::new("List Manager")).clicked() {
                    self.dialog = Some(Dialog::Catalogue(Catalogue::lists(&self.data)));
                }
            });
        });
        ScrollArea::vertical()
            .id_salt("local lists")
            .auto_shrink([false, true])
            .max_height((ui.available_height() * 0.36).max(44.))
            .show(ui, |ui| {
                for list in &self.data.lists {
                    let count = self
                        .data
                        .products
                        .iter()
                        .filter(|p| list.includes(p))
                        .count();
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 104.).max(80.);
                        ui.allocate_ui(vec2(width, 23.), |ui| {
                            ui.add(egui::Label::new(&list.name).truncate())
                                .on_hover_text(&list.name);
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let kind = if list.is_totals() {
                                "Totals"
                            } else {
                                "Packing"
                            };
                            ui.label(caption(format!("{kind}  ·  {count}")))
                                .on_hover_text(format!("{count} products"));
                        });
                    });
                }
            });
        ui.separator();
        ui.label(strong(
            format!("Stores  ({})", self.data.stores.len()),
            16.0,
        ));
        ScrollArea::vertical()
            .id_salt("local stores")
            .auto_shrink([false, false])
            .max_height((ui.available_height() - 55.0).max(42.0))
            .show(ui, |ui| {
                for store in &self.data.stores {
                    ui.horizontal(|ui| {
                        ui.label(&store.name);
                        if self.data.store_has_orders(store.id) {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(caption("Order entered").color(TEAL));
                            });
                        }
                    });
                }
            });
        if configured {
            if ui
                .add_enabled(free, Button::new("Edit stores & products…"))
                .clicked()
            {
                self.dialog = Some(Dialog::Catalogue(Catalogue::new(&self.data)));
            }
        } else if ui
            .add_enabled(free, Button::new("Set up from Excel…"))
            .on_hover_text("Choose a workbook with store tabs and packing lists.")
            .clicked()
        {
            self.browse(ui.ctx(), frame);
        }
    }
}

pub(super) fn queue_summary(draft: &Draft, review: &Review) -> String {
    let lines = line_count(draft.source_count());
    if let Some(page) = draft.pending_manual_pages().next() {
        if draft.rows.is_empty() {
            return format!("Page {}   ·   Select columns or enter orders", page + 1);
        }
        return format!("Review page {}    ·    {lines}", page + 1);
    }
    let counts = match draft.pages.len() {
        0 => format!("{lines}    ·    {}", pack_count(draft.original_total())),
        1 => format!("1 page    ·    {lines}"),
        pages => format!("{pages} pages    ·    {lines}"),
    };
    let todo = review.todo();
    let action = if todo > 0 {
        format!("{todo} to check")
    } else if draft.rows.is_empty() {
        "No orders entered".into()
    } else if review.skipped == draft.rows.len() {
        "All skipped".into()
    } else if draft.requires_check() && !draft.checked {
        if draft.pages.is_empty() {
            "Check warning".into()
        } else {
            "Check scan".into()
        }
    } else if draft.store.is_none() {
        "Choose store".into()
    } else {
        "Ready to apply".into()
    };
    format!("{counts}    ·    {action}")
}

pub(super) fn import_errors(ui: &mut Ui, errors: &[String]) -> bool {
    ui.horizontal_top(|ui| {
        let dismiss = ui.button("Dismiss").clicked();
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            ScrollArea::vertical()
                .id_salt("import errors")
                .max_height(90.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for error in errors {
                        ui.add(egui::Label::new(egui::RichText::new(error).color(ERROR)).wrap());
                    }
                });
        });
        dismiss
    })
    .inner
}

fn upload_icon(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(40.0, 38.0), egui::Sense::hover());
    let p = |x, y| r.center() + vec2(x, y);
    let line = |a, b| ui.painter().line_segment([a, b], (2.5, TEAL));
    line(p(0., -14.), p(0., 5.));
    line(p(-8., -6.), p(0., -14.));
    line(p(8., -6.), p(0., -14.));
    line(p(-14., 5.), p(-14., 12.));
    line(p(14., 5.), p(14., 12.));
    line(p(-14., 12.), p(14., 12.));
}
