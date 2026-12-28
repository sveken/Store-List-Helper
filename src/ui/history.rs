mod view;

use super::{Destination, PrintSelection, theme::*};
use crate::{
    model::Workspace,
    report::{Layouts, PrintOptions},
    storage::{Run, Storage},
};
use eframe::egui::{self, Align, Context, Layout, ScrollArea, TextEdit, Ui};
use std::path::{Path, PathBuf};
use view::Action;

#[derive(Clone, Copy, Default, Hash, PartialEq, Eq)]
enum Section {
    #[default]
    Days,
    Changes,
    Backups,
}

#[derive(Default)]
pub(super) struct History {
    section: Section,
    runs: Option<Result<Vec<Run>, String>>,
    files: Option<Result<Vec<PathBuf>, String>>,
    search: String,
    feedback: Option<Result<String, String>>,
    selected: Option<Box<Snapshot>>,
    pub(super) print: Option<PrintSelection>,
}

struct Snapshot {
    data: Workspace,
    source: String,
    from_backup: bool,
    confirming: bool,
}

impl History {
    pub fn show(
        &mut self,
        ctx: &Context,
        storage: &mut Storage,
        data: &mut Workspace,
        layouts: &Layouts,
    ) -> (bool, bool) {
        if let Some(selected) = self.selected.as_mut() {
            if selected.confirming {
                return self.confirm(ctx, storage, data);
            }
            match selected.view(ctx) {
                Action::Stay => {}
                Action::Back => self.selected = None,
                Action::Restore => selected.confirming = true,
                Action::Print => {
                    self.print = Some(PrintSelection::new(
                        &selected.data,
                        &PrintOptions {
                            layouts: layouts.clone(),
                            ..Default::default()
                        },
                        Destination::Printer,
                    ));
                    return (true, false);
                }
            }
            return (false, false);
        }
        let mut close = false;
        let modal = egui::Modal::new("history".into()).frame(card()).show(ctx, |ui| {
            ui.set_width(600.0);
            ui.horizontal(|ui| {
                ui.heading("History & backups");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Back up now")).clicked() {
                        self.section = Section::Backups;
                        self.files = None;
                        self.feedback = Some(storage.create_backup().map(|path| {
                            format!("Saved {} in data/backups.", filename(&path))
                        }));
                    }
                });
            });
            ui.horizontal(|ui| {
                for (section, label) in [
                    (Section::Days, "Past days"),
                    (Section::Changes, "Other saves"),
                    (Section::Backups, "Backups"),
                ] {
                    if tab(ui, label, self.section == section) {
                        self.section = section;
                        self.feedback = None;
                    }
                }
                if self.section != Section::Backups {
                    ui.add(TextEdit::singleline(&mut self.search)
                        .hint_text("Find a delivery or date")
                        .desired_width(f32::INFINITY));
                }
            });
            ui.label(caption(match self.section {
                Section::Days => "New day saves your previous day here. View or reprint it without changing the current day.",
                Section::Changes => "Copies saved before catalogue edits, order replacements and restores. Times are local.",
                Section::Backups => "Backups contain your orders, history and reviews. Keep them private. To restore another copy, put its .db file in data/backups and click Refresh.",
            }));
            ui.separator();
            let height = (ctx.content_rect().height() - 300.0).clamp(140.0, 330.0);
            let selected = ScrollArea::vertical()
                .id_salt(("history-list", self.section))
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.section == Section::Backups {
                        let files = self.files.get_or_insert_with(|| storage.backups());
                        backup_list(ui, files)
                    } else {
                        let runs = self.runs.get_or_insert_with(|| storage.history());
                        run_list(ui, storage, runs, &self.search, self.section)
                    }
                }).inner;
            if let Some(result) = selected {
                self.feedback = None;
                match result {
                    Ok(snapshot) => self.selected = Some(Box::new(snapshot)),
                    Err(error) => self.feedback = Some(Err(format!("Cannot open this copy. {error}"))),
                }
            }
            self.message(ui);
            ui.separator();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui.button("Close").clicked();
                if ui.button("Refresh").clicked() {
                    self.files = None;
                    self.runs = None;
                    self.feedback = None;
                }
            });
        });
        (close || modal.should_close(), false)
    }

    fn message(&self, ui: &mut Ui) {
        if let Some(result) = &self.feedback {
            match result {
                Ok(message) => ui.colored_label(TEAL, message),
                Err(error) => ui.colored_label(ERROR, error),
            };
        }
    }

    fn confirm(
        &mut self,
        ctx: &Context,
        storage: &mut Storage,
        data: &mut Workspace,
    ) -> (bool, bool) {
        // Restore the exact data reviewed here, even if the backup file changes.
        let mut restore = self.selected.take().expect("selected order");
        let selected = &restore.data;
        let packs: u64 = selected
            .orders
            .values()
            .map(|o| u64::from(o.quantity))
            .sum();
        let mut accept = false;
        let mut back = false;
        let modal = egui::Modal::new("restore-order".into()).frame(card()).show(ctx, |ui| {
            ui.set_width(465.0);
            ui.heading("Restore this order?");
            ui.label(caption(&restore.source));
            ui.separator();
            ui.label(strong(delivery(&selected.delivery), 17.0).color(TEAL));
            if selected.sample {
                ui.colored_label(ERROR, "Sample data");
            }
            ui.label(format!(
                "{} stores   ·   {} products   ·   {}   ·   {} waiting",
                selected.stores.len(), selected.products.len(), pack_count(packs), selected.imports.pending.len()
            ));
            ui.separator();
            ui.label("This replaces the order for all stores, the catalogue, saved matches and waiting reviews. Your current order will be saved in History first.");
            if restore.from_backup {
                ui.label(caption("Only the order active at backup time will be restored. The backup file and its history stay unchanged."));
            }
            self.message(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                accept = ui.add(primary("Restore order")).clicked();
                back = ui.button("Back").clicked();
            });
        });
        if back || modal.should_close() {
            self.feedback = None;
            if !restore.from_backup {
                restore.confirming = false;
                self.selected = Some(restore);
            }
            return (false, false);
        }
        if accept {
            let reason = if restore.from_backup {
                "Before restoring a backup"
            } else {
                "Before restoring from history"
            };
            match storage.save_archived(selected, reason) {
                Ok(()) => {
                    *data = restore.data;
                    return (true, true);
                }
                Err(error) => self.feedback = Some(Err(format!("Restore failed. {error}"))),
            }
        }
        self.selected = Some(restore);
        (false, false)
    }
}

fn run_list(
    ui: &mut Ui,
    storage: &Storage,
    runs: &Result<Vec<Run>, String>,
    search: &str,
    section: Section,
) -> Option<Result<Snapshot, String>> {
    let runs = match runs {
        Err(error) => {
            ui.colored_label(ERROR, error);
            return None;
        }
        Ok(runs) => runs,
    };
    let needle = search.trim().to_lowercase();
    let mut found = false;
    for run in runs {
        let is_day = matches!(
            run.reason.as_str(),
            "New day" | "Before new order" | "Sample order"
        );
        if is_day != (section == Section::Days) {
            continue;
        }
        let title = if run.delivery.trim().is_empty() {
            &run.saved_at
        } else {
            &run.delivery
        };
        if !needle.is_empty()
            && !title.to_lowercase().contains(&needle)
            && !run.saved_at.contains(&needle)
        {
            continue;
        }
        found = true;
        let details = format!(
            "{}   ·   {}   ·   {} waiting   ·   {}",
            run.saved_at,
            pack_count(run.packs),
            run.pending,
            run.reason
        );
        if row(ui, title, Some(&details)) {
            return Some(storage.archived_order(run.id).map(|data| Snapshot {
                data,
                source: format!("{}   ·   {}", run.saved_at, run.reason),
                from_backup: false,
                confirming: false,
            }));
        }
    }
    if !found {
        ui.label(if !needle.is_empty() {
            "No deliveries match this search."
        } else if section == Section::Days {
            "No past days yet. Choose New day to save your current orders."
        } else {
            "No other saved copies yet."
        });
    }
    None
}

fn backup_list(
    ui: &mut Ui,
    files: &Result<Vec<PathBuf>, String>,
) -> Option<Result<Snapshot, String>> {
    match files {
        Err(error) => {
            ui.colored_label(ERROR, error);
        }
        Ok(files) if files.is_empty() => {
            ui.label("No backups yet. Choose Back up now to make a copy.");
        }
        Ok(files) => {
            for path in files {
                let name = filename(path);
                if row(ui, &name, None) {
                    return Some(Storage::read_backup(path).map(|data| Snapshot {
                        data,
                        source: name,
                        from_backup: true,
                        confirming: true,
                    }));
                }
            }
        }
    }
    None
}

fn row(ui: &mut Ui, title: &str, details: Option<&str>) -> bool {
    let selected = ui
        .horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 120.0);
                ui.add(egui::Label::new(strong(title, 15.0)).truncate())
                    .on_hover_text(title);
                if let Some(details) = details {
                    ui.label(caption(details));
                }
            });
            ui.button(if details.is_some() {
                "View…"
            } else {
                "Restore…"
            })
            .clicked()
        })
        .inner;
    ui.separator();
    selected
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn delivery(label: &str) -> &str {
    if label.trim().is_empty() {
        "Untitled delivery"
    } else {
        label
    }
}
