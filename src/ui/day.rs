use super::{App, Editor, Inbox, ReviewUi, Step, theme::*};
use crate::{
    model::{List, Workspace},
    storage::Storage,
};
use eframe::egui::{self, Align, Context, Layout, TextEdit};

pub(super) struct NewDay {
    dates: Result<[String; 2], String>,
    delivery: String,
    clear_sample: bool,
    error: Option<String>,
}

impl NewDay {
    pub fn new(storage: &Storage) -> Self {
        Self {
            dates: storage.delivery_dates(),
            delivery: String::new(),
            clear_sample: false,
            error: None,
        }
    }

    pub fn show(&mut self, ctx: &Context, app: &mut App) -> bool {
        let data = &app.data;
        let mut start = false;
        let mut cancel = false;
        let modal = egui::Modal::new("new-day".into()).frame(card()).show(ctx, |ui| {
            ui.set_width(490.);
            ui.heading("Start a new day?");
            let waiting = data.imports.pending.len();
            if data.sample {
                ui.label("Save the example in History, clear its quantities and return to Import.");
                ui.checkbox(&mut self.clear_sample, "Also remove the sample stores, products and lists");
            } else {
                if !data.orders.is_empty() || waiting > 0 {
                    let packs: u64 = data.orders.values().map(|o| u64::from(o.quantity)).sum();
                    let label = if data.delivery.is_empty() { "Current day" } else { &data.delivery };
                    ui.label(strong(format!("{label}   ·   {} applied", pack_count(packs)), 16.).color(TEAL));
                    ui.label("History will keep a copy of this day, including your edits.");
                }
                if waiting > 0 {
                    ui.colored_label(ERROR, format!("Waiting for review ({waiting}). The queue will stay with the previous day. Restore that day from History to continue."));
                }
                ui.label(caption("Start at Import with an empty order. Keep your stores, products, lists and saved matches."));
            }
            ui.separator();
            ui.label(strong("New delivery", 16.));
            ui.add(TextEdit::singleline(&mut self.delivery)
                .char_limit(48)
                .hint_text("Date or run name (optional)")
                .desired_width(f32::INFINITY));
            match &self.dates {
                Ok(dates) => {
                    ui.horizontal(|ui| {
                        for (label, date) in ["Today", "Tomorrow"].into_iter().zip(dates) {
                            if ui.button(format!("{label}   {date}")).clicked() {
                                self.delivery.clone_from(date);
                            }
                        }
                    });
                }
                Err(error) => { ui.colored_label(ERROR, error); }
            }
            if let Some(error) = &self.error {
                ui.colored_label(ERROR, error);
            }
            ui.separator();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                start = ui.add(primary("Start new day")).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if start {
            match app.start_day(self.delivery.trim(), self.clear_sample) {
                Ok(()) => return true,
                Err(error) => self.error = Some(format!("Could not start a new day. {error}")),
            }
        }
        cancel || modal.should_close()
    }
}

impl App {
    fn start_day(&mut self, delivery: &str, clear_sample: bool) -> Result<(), String> {
        let current = &self.data;
        let mut next = Workspace {
            delivery: delivery.to_owned(),
            ..Default::default()
        };
        if current.sample && clear_sample {
            next.lists = vec![
                List::totals(5, "Totals", vec![4]),
                List::packing(4, "Products", false),
            ];
        } else {
            next.lists.clone_from(&current.lists);
            next.stores.clone_from(&current.stores);
            next.products.clone_from(&current.products);
            next.imports = current.imports.for_new_day();
        }
        let archive = !current.orders.is_empty() || !current.imports.pending.is_empty();
        // Keep the old day on screen until the archive and the new day commit together.
        if archive {
            let reason = if current.sample {
                "Sample order"
            } else {
                "New day"
            };
            self.storage.save_archived(&next, reason)?;
        } else {
            self.storage.save(&next)?;
        }
        self.data = next;
        self.return_to_import(if archive {
            "Previous day saved in History"
        } else {
            "Ready for imports"
        });
        Ok(())
    }

    pub(super) fn return_to_import(&mut self, message: &str) {
        self.step = Step::Import;
        self.editor = Editor::default();
        self.review = ReviewUi::default();
        self.inbox = Inbox::default();
        self.preview.refresh(&self.data);
        self.output_result = Some(Ok(message.into()));
    }
}

#[cfg(test)]
mod tests;
