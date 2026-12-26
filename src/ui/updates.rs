use super::{App, Dialog, theme::*};
use crate::update::{Pending, Status, Updater};
use eframe::egui::{self, Align, Context, Layout, Ui, ViewportCommand};
use std::{path::Path, sync::atomic::Ordering, sync::mpsc::Sender};

const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

impl App {
    pub fn enable_updates(&mut self, folder: &Path, send: Sender<Pending>) {
        self.updates = Some(Updater::new(folder, send));
    }

    pub(super) fn version_button(&mut self, ui: &mut Ui) {
        let Some(updates) = &self.updates else { return };
        let available = matches!(updates.status, Status::Available(_));
        let label = if available {
            "Update available"
        } else {
            VERSION
        };
        let button = egui::Button::new(strong(label, 13.).color(TEAL)).fill(if available {
            TINT
        } else {
            WHITE
        });
        let free = !self.inbox.busy() && self.dialog.is_none();
        if ui
            .add_enabled(free, button)
            .on_hover_text("Check for updates and manage automatic checks")
            .on_disabled_hover_text("Finish importing or close the open dialog first.")
            .clicked()
        {
            self.dialog = Some(Dialog::Updates);
        }
    }

    pub(super) fn poll_updates(&mut self, ctx: &Context) -> bool {
        let Some(updates) = &mut self.updates else {
            return false;
        };
        if ctx.input(|i| i.viewport().close_requested())
            && matches!(updates.status, Status::Downloading { .. })
        {
            updates.cancel();
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        let ready = matches!(self.dialog, Some(Dialog::Updates))
            && !self.inbox.busy()
            && self.save_error.is_none();
        if let Some(delay) = updates.poll(ready) {
            ctx.request_repaint_after(delay);
        }
        if matches!(updates.status, Status::Restarting) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return true;
        }
        false
    }

    pub(super) fn update_dialog(&mut self, ctx: &Context) -> bool {
        let Some(updates) = &mut self.updates else {
            return true;
        };
        let mut close = false;
        let modal = egui::Modal::new("updates".into())
            .frame(card())
            .show(ctx, |ui| {
                ui.set_width(440.);
                ui.horizontal(|ui| {
                    ui.heading("Software updates");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(caption(format!("Installed   {VERSION}")));
                    });
                });
                ui.separator();
                details(ui, &updates.status);
                ui.separator();
                let mut automatic = updates.automatic();
                if ui
                    .checkbox(&mut automatic, "Automatically check once a day")
                    .changed()
                {
                    updates.set_automatic(automatic);
                }
                ui.label(caption(
                    "Update checks contact GitHub. Your orders and scans stay on this PC.",
                ));
                if let Some(e) = &updates.settings_error {
                    ui.colored_label(ERROR, e);
                }
                ui.separator();
                let can_install = self.save_error.is_none() && !self.inbox.busy();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = actions(ui, updates, can_install);
                });
            });
        if modal.should_close() && matches!(updates.status, Status::Downloading { .. }) {
            updates.cancel();
            return false;
        }
        close || modal.should_close()
    }
}

fn details(ui: &mut Ui, status: &Status) {
    match status {
        Status::Idle => {
            ui.label("Check GitHub for a newer version of Store List Helper.");
        }
        Status::Checking(_) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking GitHub for updates…");
            });
        }
        Status::Current => {
            ui.label(strong("You're up to date.", 16.).color(TEAL));
        }
        Status::Failed(e) => {
            ui.colored_label(ERROR, e);
        }
        Status::Available(release) => {
            ui.label(strong(format!("Version {} is available", release.version), 17.).color(TEAL));
            ui.label(caption(format!(
                "Windows x64   ·   {:.1} MB",
                release.size as f64 / 1_000_000.
            )));
            if !release.notes.trim().is_empty() {
                ui.add_space(3.);
                ui.label(strong("Release notes", 14.));
                egui::ScrollArea::vertical()
                    .max_height(130.)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(&release.notes).wrap());
                    });
            }
            ui.add_space(4.);
            ui.label("Close other copies first. The app will verify the download, back up your workspace and restart.");
        }
        Status::Downloading {
            release, progress, ..
        } => {
            let bytes = progress.received.load(Ordering::Relaxed);
            ui.label(if progress.cancel.load(Ordering::Relaxed) {
                "Cancelling download…"
            } else if bytes == release.size {
                "Verifying the signed package…"
            } else {
                "Downloading from GitHub…"
            });
            ui.add(egui::ProgressBar::new(bytes as f32 / release.size as f32).show_percentage());
        }
        Status::Restarting => {
            ui.label("Restarting…");
        }
    }
}

fn actions(ui: &mut Ui, updates: &mut Updater, can_install: bool) -> bool {
    match updates.status {
        Status::Downloading { .. } => {
            if ui.button("Cancel download").clicked() {
                updates.cancel();
            }
            false
        }
        Status::Available(_) => {
            if ui
                .add_enabled(can_install, primary("Download and restart"))
                .clicked()
            {
                updates.download();
                ui.ctx().request_repaint();
            }
            ui.button("Remind me later").clicked()
        }
        _ => {
            if !matches!(updates.status, Status::Checking(_))
                && ui.add(primary("Check for updates")).clicked()
            {
                updates.check();
                ui.ctx().request_repaint();
            }
            ui.button("Close").clicked()
        }
    }
}
