use super::{App, Dialog, Filter, ReviewUi, Step};
use crate::import::{Choice, Draft, Review, Scope};
use crate::ui::theme::*;
use eframe::egui::{Align, Button, Checkbox, Label, Layout, Ui, vec2};

const BUTTON_WIDTH: f32 = 168.0;

impl ReviewUi {
    pub(super) fn footer_error(&self) -> Option<&str> {
        self.error.as_deref().or_else(|| self.photos.error())
    }

    fn show_issues(&mut self, ui: &mut Ui, review: &Review) {
        let label = match review.todo() {
            0 => return,
            1 => "1 line still needs review".to_owned(),
            n => format!("{n} lines still need review"),
        };
        if ui
            .add(Button::new(strong(label, 14.0).color(TEAL)).fill(TINT))
            .on_hover_text("Clear the search and show all lines that need review")
            .clicked()
        {
            self.search.clear();
            self.filter = Filter::Issues;
            self.jump = review.issues.iter().position(Option::is_some);
            self.highlight = self.jump;
        }
    }
}

impl App {
    pub(super) fn review_footer(
        &mut self,
        ui: &mut Ui,
        review: &Review,
        scanned: bool,
        changed: &mut bool,
    ) {
        let index = self.review.index;
        let store = self.data.imports.pending[index].store;
        let replace = store.is_some_and(|id| self.data.store_has_orders(id));
        let name = self
            .data
            .stores
            .iter()
            .find(|s| Some(s.id) == store)
            .map(|s| s.name.as_str());
        let draft = &mut self.data.imports.pending[index];
        if let Some(message) = self.review.footer_error() {
            ui.colored_label(ERROR, message);
        }
        ui.horizontal(|ui| {
            if ui.button("Back to import").clicked() {
                self.step = Step::Import;
            }
            let all_skipped = review.skipped == draft.rows.len();
            let recheck = self.review.was_checked && !draft.checked;
            let pending = draft.pending_manual_pages().next();
            if let Some(page) = pending {
                ui.colored_label(AMBER, format!("Finish page {} before applying.", page + 1));
            } else if draft.rows.is_empty() {
                ui.label(caption("No orders entered. Open View source to add lines or remove this file in Import."));
            } else if all_skipped && draft.rows.iter().any(|r| r.source.blank()) {
                ui.colored_label(AMBER, "No orders selected. Check Blanks & dashes for missed marks.");
            } else if all_skipped {
                ui.colored_label(ERROR, "All lines skipped. Remove this file in Import.");
            } else {
                self.review.show_issues(ui, review);
            }
            let remember = draft
                .rows
                .iter()
                .filter(|r| draft.scope(r) != Scope::Once)
                .count();
            if remember > 0 {
                let noun = if remember == 1 { "match" } else { "matches" };
                ui.label(caption(format!("{remember} {noun} will be saved")).color(TEAL));
            } else if !recheck && !all_skipped && pending.is_none() {
                ui.label(caption(if draft.rows.iter().all(|row| row.source.manual_page.is_some()) {
                    "Click a page to review it or a product to change it."
                } else {
                    "Click a product to change or remember a match."
                }));
            }
            if recheck && pending.is_none() && !all_skipped {
                let message = if scanned {
                    "Order changed. Check it against the scan again."
                } else {
                    "Order changed. Check it against the PDF again."
                };
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.colored_label(AMBER, message);
                });
            }
        });
        ui.separator();
        let can_finish = self.dialog.is_none() && self.review.photos.error().is_none();
        let apply = ui
            .horizontal(|ui| {
                totals(ui, draft, review, name);
                if draft.requires_check() {
                    let label = if scanned {
                        "Checked against scan"
                    } else if !draft.pages.is_empty() {
                        "Checked against PDF"
                    } else {
                        "Warnings reviewed"
                    };
                    let enabled = can_finish && !*changed && draft.ready_for_check(review);
                    let check = Checkbox::new(&mut draft.checked, strong(label, 14.0));
                    if ui.add_enabled(enabled, check).changed() {
                        self.review.was_checked = draft.checked;
                        *changed = true;
                    }
                }
                let enabled =
                    can_finish && !*changed && self.save_error.is_none() && draft.can_apply(review);
                apply_button(ui, replace, enabled)
            })
            .inner;
        if apply {
            if replace {
                self.dialog = Some(Dialog::Replace(index));
            } else {
                *changed = self.apply(index, false);
            }
        }
    }
}

fn apply_button(ui: &mut Ui, replace: bool, enabled: bool) -> bool {
    let label = if replace {
        "Replace store order…"
    } else {
        "Apply store order"
    };
    let button = if enabled {
        primary(label)
    } else {
        Button::new(strong(label, 14.0).color(MUTED)).fill(CANVAS)
    };
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.visuals_mut().disabled_alpha = 0.8;
        ui.add_enabled(enabled, button.min_size(vec2(BUTTON_WIDTH, 34.0)))
            .clicked()
    })
    .inner
}

fn totals(ui: &mut Ui, draft: &Draft, review: &Review, store: Option<&str>) {
    let skipped = draft
        .rows
        .iter()
        .filter(|r| r.choice == Choice::Skip && !r.source.blank())
        .count();
    ui.vertical(|ui| {
        // Reserve the right side for the checkbox and button, in keyboard order.
        ui.set_width(ui.available_width() - BUTTON_WIDTH - 180.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.spacing_mut().interact_size.y = 20.0;
        ui.horizontal(|ui| {
            if let Some(name) = store {
                ui.scope(|ui| {
                    ui.set_max_width(ui.available_width() - 150.0);
                    ui.add(Label::new(strong(name, 16.0)).truncate());
                });
            } else {
                ui.colored_label(ERROR, "Choose a store to continue");
            }
            ui.label("·");
            ui.label(strong(pack_count(review.regular + review.special), 16.0));
        });
        ui.label(caption(format!(
            "{} regular   ·   {} on special   ·   {} skipped",
            review.regular,
            review.special,
            line_count(skipped)
        )));
    });
}
