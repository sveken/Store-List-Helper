use eframe::egui::{
    self, Align, Align2, Checkbox, Color32, ComboBox, Id, Rect, ScrollArea, Sense, TextEdit, Ui,
    UiBuilder, pos2, vec2,
};

use super::theme::*;
use crate::model::{Order, Store, Workspace};

#[derive(Default)]
pub struct Editor {
    store: i64,
    search: String,
    filter: Option<i64>,
    warning: Option<String>,
    editing: Option<Edit>,
}

struct Edit {
    field: Id,
    original: Order,
    text: String,
}

fn quantity(text: &str) -> Result<u32, &'static str> {
    let value = text.trim();
    if value.is_empty() {
        return Ok(0);
    }
    if value.bytes().all(|c| c.is_ascii_digit())
        && let Ok(n @ 0..=9999) = value.parse()
    {
        return Ok(n);
    }
    Err("Use a whole number from 0 to 9999. The last edit was rejected.")
}

fn field_id(store: i64, product: i64) -> Id {
    Id::new(("quantity", store, product))
}

impl Editor {
    pub fn select_store(&mut self, store: i64) {
        *self = Self {
            store,
            ..Self::default()
        };
    }

    pub fn show(&mut self, ui: &mut Ui, data: &mut Workspace) -> bool {
        let mut changed = false;
        if !data.stores.iter().any(|s| s.id == self.store) {
            self.store = data.stores.first().map_or(0, |s| s.id);
        }
        let store = data.stores.iter().find(|s| s.id == self.store);
        ui.horizontal(|ui| {
            ui.label(strong("Order sheet", 21.0));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let width = (ui.available_width() - 85.0).clamp(115.0, 228.0);
                changed |= ui
                    .add(
                        TextEdit::singleline(&mut data.delivery)
                            .char_limit(48)
                            .hint_text("Date or run name")
                            .desired_width(width)
                            .margin(egui::Margin::symmetric(8, 5)),
                    )
                    .changed();
                ui.label(caption("Delivery"));
            });
        });
        ui.add_space(5.0);
        let Some(store) = store else {
            ui.label("Open Catalogue to add your stores and products.");
            return changed;
        };
        ui.horizontal(|ui| {
            ui.label(caption("Store"));
            ComboBox::from_id_salt("store")
                .selected_text(strong(&store.name, 15.0).color(TEAL))
                .width((ui.available_width() * 0.40).clamp(132.0, 235.0))
                .show_ui(ui, |ui| {
                    for store in &data.stores {
                        ui.selectable_value(&mut self.store, store.id, &store.name);
                    }
                });
            let search_width = (ui.available_width() - 30.0).max(70.0);
            ui.add(
                TextEdit::singleline(&mut self.search)
                    .hint_text("Search products")
                    .desired_width(search_width)
                    .margin(egui::Margin::symmetric(9, 5)),
            );
            if !self.search.is_empty()
                && ui.small_button("×").on_hover_text("Clear search").clicked()
            {
                self.search.clear();
            }
        });
        super::catalogue::specials_notice(ui, &data.stores, self.store);
        let special_hint = match Store::group_for(&data.stores, self.store) {
            Some(group) => format!("Tick or untick this product for all stores in “{group}”."),
            None => "Mark this product as on special for this store only.".to_owned(),
        };
        let shared = data.shared_specials(self.store);
        let query = self.search.trim().to_lowercase();
        ui.horizontal(|ui| {
            ui.label(caption("Packing list"));
            let selected = self
                .filter
                .and_then(|id| data.list(id))
                .map_or("All products", |l| l.name.as_str());
            ComboBox::from_id_salt("packing-filter")
                .width(ui.available_width().min(315.))
                .truncate()
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.filter, None, "All products");
                    for list in data.packing_lists() {
                        ui.selectable_value(&mut self.filter, Some(list.id), &list.name);
                    }
                });
        });
        let rows: Vec<_> = data
            .products
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                self.filter.is_none_or(|id| p.lists.contains(&id))
                    && p.name.to_lowercase().contains(&query)
            })
            .map(|(i, p)| (i, p.id))
            .collect();
        let target =
            super::quantity::next(ui, rows.iter().map(|&(_, id)| field_id(self.store, id)));
        ui.add_space(4.0);
        let columns = Columns::new(ui);
        let height = (ui.available_height() - 76.0).max(72.0);
        ScrollArea::vertical()
            .id_salt("orders")
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if rows.is_empty() {
                    ui.add_space(18.0);
                    ui.label(if data.products.is_empty() {
                        "Open Catalogue to add a product."
                    } else {
                        "No products match this filter."
                    });
                }
                for (index, product) in rows {
                    let item = &data.products[index];
                    let mut order = data.order(self.store, product);
                    if order.quantity == 0 {
                        order.special = shared.contains(&product);
                    }
                    let id = field_id(self.store, product);
                    let (row, hover) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 41.0), Sense::hover());
                    let y = row.center().y;
                    let focused = ui.memory(|mem| mem.has_focus(id));
                    if focused || hover.hovered() {
                        ui.painter()
                            .rect_filled(row, 0, Color32::from_rgb(243, 250, 249));
                    }
                    ui.painter()
                        .hline(row.x_range(), row.bottom() - 0.5, (1.0, CANVAS));
                    let product_rect = Rect::from_min_max(
                        pos2(row.left() + 8.0, row.top()),
                        pos2(columns.list - 6.0, row.bottom()),
                    );
                    let mut label = ui.new_child(
                        UiBuilder::new()
                            .max_rect(product_rect)
                            .layout(egui::Layout::left_to_right(Align::Center)),
                    );
                    label
                        .add(egui::Label::new(&item.name).truncate())
                        .on_hover_text(&item.name);
                    let memberships = super::catalogue::membership_names(&data.lists, &item.lists);
                    let mut list_cell = ui.new_child(
                        UiBuilder::new()
                            .max_rect(Rect::from_min_max(
                                pos2(columns.list, row.top()),
                                pos2(columns.order - 47., row.bottom()),
                            ))
                            .layout(egui::Layout::left_to_right(Align::Center)),
                    );
                    let text = if item.lists.len() > 1 {
                        format!("{} lists", item.lists.len())
                    } else {
                        memberships.clone()
                    };
                    list_cell
                        .add(egui::Label::new(caption(text).color(TEAL)).truncate())
                        .on_hover_text(memberships);
                    let field = Rect::from_center_size(pos2(columns.order, y), vec2(82.0, 32.0));
                    if let Some(updated) =
                        self.edit_quantity(ui, field, id, order, target == Some(id))
                    {
                        data.set_order(self.store, product, updated);
                        changed = true;
                    }
                    let mut order = data.order(self.store, product);
                    let check = Rect::from_center_size(pos2(columns.special, y), vec2(32.0, 30.0));
                    let mut cell = ui.new_child(
                        UiBuilder::new()
                            .max_rect(check)
                            .id_salt(("special", self.store, product))
                            .layout(egui::Layout::centered_and_justified(
                                egui::Direction::TopDown,
                            )),
                    );
                    if order.special {
                        cell.visuals_mut().widgets.inactive.bg_fill = TINT;
                        cell.visuals_mut().widgets.inactive.bg_stroke.color = TEAL;
                        cell.visuals_mut().widgets.inactive.fg_stroke = (2.0, TEAL).into();
                    }
                    let special = cell
                        .add_enabled(
                            order.quantity != 0,
                            Checkbox::without_text(&mut order.special),
                        )
                        .on_hover_text(&special_hint);
                    if special.changed() {
                        data.set_order(self.store, product, order);
                        changed = true;
                    }
                }
            });
        if self
            .editing
            .as_ref()
            .is_some_and(|edit| !ui.memory(|m| m.has_focus(edit.field)))
        {
            self.editing = None;
        }
        let mut regular = 0_u64;
        let mut special = 0_u64;
        for (&(store_id, _), order) in &data.orders {
            if store_id == self.store {
                let total = if order.special {
                    &mut special
                } else {
                    &mut regular
                };
                *total += u64::from(order.quantity);
            }
        }
        ui.horizontal(|ui| {
            ui.label(caption("This store"));
            ui.label(strong(format!("{} total", regular + special), 16.0));
            ui.label(caption(format!(
                "{regular} regular   /   {special} on special"
            )));
        });
        if let Some(message) = &self.warning {
            ui.colored_label(ERROR, message);
        } else {
            ui.label(caption(
                "Enter moves down   ·   Shift + Enter moves up   ·   0 clears an order",
            ));
        }
        changed
    }

    fn edit_quantity(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        id: Id,
        order: Order,
        focus: bool,
    ) -> Option<Order> {
        let current = self.editing.as_ref().filter(|edit| edit.field == id);
        let mut text = match current {
            Some(edit) => edit.text.clone(),
            None if order.quantity == 0 => String::new(),
            None => order.quantity.to_string(),
        };
        let response = ui.place(
            rect,
            TextEdit::singleline(&mut text)
                .id(id)
                .font(semibold(16.0))
                .horizontal_align(Align::Center)
                .vertical_align(Align::Center)
                .hint_text("–")
                .margin(egui::Margin::symmetric(5, 4)),
        );
        super::quantity::select(&response, focus, &text);
        if !response.changed() {
            return None;
        }
        // Keep invalid input intact while editing. Otherwise typing "1.5" can
        // drop the decimal point and silently turn into an order for 15.
        let original = current.map_or(order, |edit| edit.original);
        let result = quantity(&text);
        self.editing = Some(Edit {
            field: id,
            original,
            text,
        });
        let updated = match result {
            Ok(quantity) => {
                self.warning = None;
                Order {
                    quantity,
                    special: original.special,
                }
            }
            Err(message) => {
                self.warning = Some(message.to_owned());
                original
            }
        };
        (updated != order).then_some(updated)
    }
}

struct Columns {
    list: f32,
    order: f32,
    special: f32,
}

impl Columns {
    fn new(ui: &mut Ui) -> Self {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        let right = area.right();
        let columns = Self {
            list: right - 278.0,
            order: right - 156.0,
            special: right - 57.0,
        };
        ui.painter().rect_filled(area, 4, CANVAS);
        for (label, x, align) in [
            ("Product", area.left() + 8.0, Align2::LEFT_CENTER),
            ("List", columns.list, Align2::LEFT_CENTER),
            ("Order", columns.order, Align2::CENTER_CENTER),
            ("On special", columns.special, Align2::CENTER_CENTER),
        ] {
            ui.painter().text(
                pos2(x, area.center().y),
                align,
                label,
                semibold(13.0),
                MUTED,
            );
        }
        columns
    }
}

#[cfg(test)]
mod tests;
