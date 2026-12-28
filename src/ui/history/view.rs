use super::{Snapshot, delivery};
use crate::ui::theme::*;
use eframe::egui::{self, Align, Context, Layout, ScrollArea, Ui};

pub(super) enum Action {
    Stay,
    Back,
    Restore,
    Print,
}

impl Snapshot {
    pub(super) fn view(&self, ctx: &Context) -> Action {
        let data = &self.data;
        let mut action = Action::Stay;
        let modal = egui::Modal::new("saved-day".into()).frame(card()).show(ctx, |ui| {
            ui.set_width(625.);
            ui.horizontal(|ui| {
                ui.heading(delivery(&data.delivery));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(caption(if data.sample { "Sample  ·  Read only" } else { "Read only" }).color(TEAL));
                });
            });
            ui.label(caption(&self.source));
            let total: u64 = data.orders.values().map(|o| u64::from(o.quantity)).sum();
            let special: u64 = data.orders.values().filter(|o| o.special).map(|o| u64::from(o.quantity)).sum();
            ui.label(strong(format!("{}    ·    {} regular    /    {special} on special", pack_count(total), total-special),16.));
            ui.separator();
            ScrollArea::vertical().id_salt(("day-details", &self.source))
                .max_height((ctx.content_rect().height() - 260.).clamp(135., 460.))
                .auto_shrink([false, false]).show(ui, |ui| {
                    if !data.imports.pending.is_empty() {
                        ui.colored_label(ERROR, "Unfinished reviews. Restore this day to finish them before printing.");
                        for draft in &data.imports.pending {
                            ui.add(egui::Label::new(&draft.filename).truncate()).on_hover_text(&draft.filename);
                        }
                        ui.separator();
                    }
                    self.store_orders(ui);
                });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Back to history").clicked() {
                    action = Action::Back;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(total > 0 && data.imports.pending.is_empty(), primary("Print or export…")).clicked() {
                        action = Action::Print;
                    }
                    if ui.button("Restore…").clicked() {
                        action = Action::Restore;
                    }
                });
            });
        });
        if modal.should_close() {
            Action::Back
        } else {
            action
        }
    }

    fn store_orders(&self, ui: &mut Ui) {
        let data = &self.data;
        if data.orders.is_empty() {
            ui.label("No store orders applied.");
        }
        for store in &data.stores {
            let packs = data
                .orders
                .iter()
                .filter(|((id, _), _)| *id == store.id)
                .map(|(_, order)| u64::from(order.quantity))
                .sum::<u64>();
            if packs == 0 {
                continue;
            }
            ui.horizontal(|ui| {
                ui.label(strong(&store.name, 16.).color(TEAL));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(strong(pack_count(packs), 15.).color(TEAL));
                });
            });
            for product in &data.products {
                let Some(item) = data.orders.get(&(store.id, product.id)) else {
                    continue;
                };
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width() - 160., 20.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(egui::Label::new(&product.name).truncate())
                                .on_hover_text(&product.name);
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(strong(item.quantity.to_string(), 15.));
                        if item.special {
                            ui.label(caption("On special").color(TEAL));
                        }
                    });
                });
            }
            ui.separator();
        }
    }
}
