mod photos;
mod picker;
mod table;
pub(in crate::ui) use photos::Viewer;
pub(in crate::ui) use picker::Picker;

use super::{App, Dialog, Step, dialogs, theme::*};
use crate::import::{Choice, Draft, Scope, SuggestionCache};
use crate::model::Store;
use eframe::egui::{Align, ComboBox, Context, Layout, TextEdit, Ui};

#[derive(Default)]
pub(super) struct ReviewUi {
    index: usize,
    filter: Filter,
    search: String,
    error: Option<String>,
    photos: photos::Photos,
    suggestions: SuggestionCache,
    jump: Option<usize>,
    highlight: Option<usize>,
    open_page: Option<Viewer>,
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Filter {
    #[default]
    All,
    Issues,
    Special,
    Blanks,
}

fn source_hint(details: &str, retry_name: &str) -> String {
    if retry_name.is_empty() {
        details.to_owned()
    } else {
        format!("{details}\nSecond reading   ·   {retry_name}")
    }
}

impl ReviewUi {
    pub fn selected(&self) -> usize {
        self.index
    }

    pub fn select(&mut self, index: usize) {
        *self = Self {
            index,
            ..Default::default()
        };
    }
}

impl App {
    pub(super) fn review_screen(&mut self, ui: &mut Ui) {
        card().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let mut changed = false;
            let mut selected = self.review.index.min(self.data.imports.pending.len() - 1);
            ui.horizontal(|ui| {
                ui.heading("Scan & fix");
                let pending = &self.data.imports.pending;
                let title =
                    |i: usize| format!("{} / {}     {}", i + 1, pending.len(), pending[i].filename);
                let width = (ui.available_width() - 330.0).clamp(260.0, 550.0);
                ComboBox::from_id_salt("review files")
                    .width(width)
                    .truncate()
                    .selected_text(title(selected))
                    .show_ui(ui, |ui| {
                        for i in 0..pending.len() {
                            ui.selectable_value(&mut selected, i, title(i));
                        }
                    });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    changed |= ui
                        .add(
                            TextEdit::singleline(&mut self.data.delivery)
                                .char_limit(48)
                                .hint_text("Date or run name")
                                .desired_width(192.0),
                        )
                        .changed();
                    ui.label(caption("Delivery"));
                });
            });
            if selected != self.review.index {
                self.review.select(selected);
            }
            let draft = &self.data.imports.pending[selected];
            let hint = draft.suggested_store(&self.data);
            let review = draft.review_with(&self.data, Some(&mut self.review.suggestions));
            let draft = &mut self.data.imports.pending[selected];
            let scanned = draft.rows.iter().any(|r| r.source.scan.is_some());
            let source_count = draft.source_count();
            ui.horizontal(|ui| {
                changed |= store_controls(ui, draft, &self.data.stores, hint);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !draft.pages.is_empty() && ui.button("View source").clicked() {
                        self.review.open_page = Some(Viewer::new(0, None));
                    }
                    ui.label(caption(format!(
                        "{}   /   {}{}",
                        line_count(source_count),
                        pack_count(draft.original_total()),
                        if scanned { " estimated" } else { "" }
                    )));
                });
            });
            if draft.requires_check() {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(ERROR, draft.warnings.join("  "));
                    changed |= ui
                        .checkbox(
                            &mut draft.checked,
                            if scanned {
                                "Checked against scan"
                            } else {
                                "I’ve checked this"
                            },
                        )
                        .changed();
                });
            }
            let todo = review.todo();
            ui.horizontal(|ui| {
                for (label, filter) in [
                    (
                        if scanned {
                            format!(
                                "Marked ({})",
                                draft
                                    .rows
                                    .iter()
                                    .filter(|r| !r.source.blank() || r.choice != Choice::Skip)
                                    .count()
                            )
                        } else {
                            format!("All ({source_count})")
                        },
                        Filter::All,
                    ),
                    (format!("Needs review ({todo})"), Filter::Issues),
                    ("On special".into(), Filter::Special),
                ] {
                    if tab(ui, &label, self.review.filter == filter) {
                        self.review.filter = filter;
                    }
                }
                if scanned && tab(ui, "Blanks & dashes", self.review.filter == Filter::Blanks) {
                    self.review.filter = Filter::Blanks;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.review.search.is_empty() && ui.button("Clear").clicked() {
                        self.review.search.clear();
                    }
                    ui.add(
                        TextEdit::singleline(&mut self.review.search)
                            .desired_width(ui.available_width().clamp(115., 225.))
                            .hint_text("Search name or code"),
                    );
                });
            });
            let (pick, table_changed) = self.review.table(ui, draft, &review, &self.data.products);
            changed |= table_changed;
            if table_changed && !draft.pages.is_empty() {
                draft.checked = false;
            }
            if let Some(message) = self
                .review
                .error
                .as_deref()
                .or_else(|| self.review.photos.error())
            {
                ui.colored_label(ERROR, message);
            }
            ui.horizontal(|ui| {
                let remember = draft
                    .rows
                    .iter()
                    .filter(|r| draft.scope(r) != Scope::Once)
                    .count();
                if remember > 0 {
                    ui.label(caption(format!("Save {remember} matches on Apply")).color(TEAL));
                } else {
                    ui.label(caption("Click a product to change or remember a match."));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(caption(format!(
                        "{} regular   /   {} on special   /   {} skipped",
                        review.regular,
                        review.special,
                        draft
                            .rows
                            .iter()
                            .filter(|r| r.choice == Choice::Skip && !r.source.blank())
                            .count()
                    )));
                    ui.label(strong(pack_count(review.regular + review.special), 16.0));
                });
            });
            let can_apply = draft.can_apply(&review)
                && self.save_error.is_none()
                && self.review.photos.error().is_none()
                && !changed;
            let mut apply = false;
            ui.horizontal(|ui| {
                if ui.button("Back to import").clicked() {
                    self.step = Step::Import;
                }
                if draft.store.is_none() {
                    ui.colored_label(ERROR, "Choose a store to continue.");
                } else if todo > 0 {
                    ui.colored_label(ERROR, format!("Still to review  ·  {}", line_count(todo)));
                } else if review.skipped == draft.rows.len() {
                    ui.colored_label(ERROR, "All lines skipped. Remove this file in Import.");
                } else if draft.requires_check() && !draft.checked {
                    ui.colored_label(ERROR, "Check the warning above.");
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    apply = ui
                        .add_enabled(can_apply, primary("Apply store order"))
                        .clicked();
                });
            });
            if let Some(page) = self.review.open_page.take() {
                self.dialog = Some(Dialog::Scan(page));
            } else if let Some(i) = pick {
                self.dialog = Some(Dialog::Pick(Picker::new(
                    &self.data,
                    selected,
                    i,
                    review.suggestions[i],
                )));
            }
            if apply {
                let store = self.data.imports.pending[selected].store.unwrap();
                if self.data.store_has_orders(store) {
                    self.dialog = Some(Dialog::Replace(selected));
                } else {
                    changed = self.apply(selected, false);
                }
            }
            if changed {
                self.save(ui.ctx());
            }
        });
    }

    fn apply(&mut self, index: usize, replace: bool) -> bool {
        match self.data.apply_import(index, replace) {
            Ok(store) => {
                if replace {
                    self.archive_reason = Some("Before replacing a store order");
                }
                self.editor.select_store(store);
                self.review
                    .select(index.min(self.data.imports.pending.len().saturating_sub(1)));
                self.step = Step::Review;
                true
            }
            Err(error) => {
                self.review.error = Some(error);
                false
            }
        }
    }

    pub(super) fn confirm_replace(&mut self, ctx: &Context, index: usize) -> (bool, bool) {
        let draft = &self.data.imports.pending[index];
        let store = self
            .data
            .stores
            .iter()
            .find(|s| Some(s.id) == draft.store)
            .unwrap();
        let total: u64 = self
            .data
            .orders
            .iter()
            .filter(|((s, _), _)| *s == store.id)
            .map(|(_, o)| u64::from(o.quantity))
            .sum();
        let message = format!(
            "{} already has {} entered. This replaces its entire order, including any manual changes. Other stores are unaffected.",
            store.name,
            pack_count(total)
        );
        let (close, replace) = dialogs::confirm(
            ctx,
            "Replace this store’s order?",
            &message,
            "Replace order",
        );
        (close, replace && self.apply(index, true))
    }
}

fn store_controls(ui: &mut Ui, draft: &mut Draft, stores: &[Store], hint: Option<i64>) -> bool {
    ui.label(caption("Store"));
    let old = draft.store;
    let mut chosen = old;
    let label = stores
        .iter()
        .find(|s| Some(s.id) == draft.store)
        .map_or("Choose a store…", |s| s.name.as_str());
    ComboBox::from_id_salt("assign store")
        .width(200.0)
        .selected_text(strong(label, 15.0).color(TEAL))
        .show_ui(ui, |ui| {
            for store in stores {
                ui.selectable_value(&mut chosen, Some(store.id), &store.name);
            }
        });
    if draft.store.is_none()
        && let Some(store) = stores.iter().find(|s| Some(s.id) == hint)
        && ui
            .button(format!("Use {}?", store.name))
            .on_hover_text("Suggested from the filename")
            .clicked()
    {
        chosen = hint;
    }
    if old != chosen {
        draft.set_store(chosen);
        return true;
    }
    false
}
