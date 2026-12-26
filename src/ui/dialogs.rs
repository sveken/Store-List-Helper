use super::{preview::layout_summary, theme::*};
use crate::{
    model::Workspace,
    report::{Page, PrintOptions, Report},
};
use eframe::egui::{self, Align, Context, Layout, Ui};

pub struct PrintSelection {
    lists: Vec<PrintItem>,
    delivery: String,
}

struct PrintItem {
    name: String,
    report: Report,
    selected: bool,
}

impl PrintSelection {
    pub fn new(data: &Workspace, options: &PrintOptions) -> Self {
        let lists = data
            .lists
            .iter()
            .map(|list| {
                let report = list.report(data, options);
                PrintItem {
                    name: list.name.clone(),
                    selected: !report.pages.is_empty(),
                    report,
                }
            })
            .collect();
        Self {
            lists,
            delivery: data.delivery.clone(),
        }
    }

    pub fn show(&mut self, ctx: &Context) -> (bool, Vec<Page>) {
        let mut proceed = false;
        let mut cancel = false;
        let response = egui::Modal::new("choose-print".into())
            .frame(card())
            .show(ctx, |ui| {
                ui.set_width(480.0);
                ui.heading("Print lists");
                if !self.delivery.is_empty() {
                    ui.label(strong(&self.delivery, 16.).color(TEAL));
                }
                ui.label(caption(
                    "A4 portrait   ·   Choose your printer on the next screen.",
                ));
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 290.).max(120.))
                    .show(ui, |ui| {
                        for list in &mut self.lists {
                            let plan = list.report.pagination;
                            ui.horizontal(|ui| {
                                ui.allocate_ui(egui::vec2(270., 32.), |ui| {
                                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                                    ui.add_enabled(
                                        plan.pages > 0,
                                        egui::Checkbox::new(&mut list.selected, &list.name),
                                    )
                                    .on_hover_text(&list.name);
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(caption(layout_summary(plan)));
                                });
                            });
                        }
                    });
                ui.separator();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    proceed = ui
                        .add_enabled(
                            self.lists.iter().any(|l| l.selected),
                            primary("Choose printer…"),
                        )
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        let mut pages = Vec::new();
        if proceed {
            for list in &mut self.lists {
                if list.selected {
                    pages.append(&mut list.report.pages);
                }
            }
        }
        (cancel || proceed || response.should_close(), pages)
    }
}

pub fn confirm_discard(ctx: &Context) -> (bool, bool) {
    let mut discard = false;
    let mut cancel = false;
    let response = egui::Modal::new("discard".into())
        .frame(card())
        .show(ctx, |ui| {
            ui.set_width(390.0);
            ui.heading("Unsaved changes");
            ui.label("The last save failed. Closing now will lose your unsaved changes.");
            ui.horizontal(|ui: &mut Ui| {
                cancel = ui.add(primary("Keep editing")).clicked();
                discard = ui.button("Discard and exit").clicked();
            });
        });
    (cancel || discard || response.should_close(), discard)
}

pub fn confirm(ctx: &Context, title: &str, message: &str, action: &str) -> (bool, bool) {
    let mut accept = false;
    let mut close = false;
    let modal = egui::Modal::new("confirm".into())
        .frame(card())
        .show(ctx, |ui| {
            ui.set_width(425.0);
            ui.heading(title);
            ui.label(message);
            ui.separator();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                accept = ui.add(primary(action)).clicked();
                close = ui.button("Cancel").clicked();
            });
        });
    (accept || close || modal.should_close(), accept)
}
