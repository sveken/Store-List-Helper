use super::{Catalogue, TEAL, caption, name_field};
use crate::model::Store;
use eframe::egui::{Button, ComboBox, Key, Label, PopupCloseBehavior, TextEdit, Ui, vec2};
use std::collections::BTreeSet;

pub(in crate::ui) fn specials_notice(ui: &mut Ui, stores: &[Store], store: i64) {
    let Some(group) = Store::group_for(stores, store) else {
        return;
    };
    let members = stores
        .iter()
        .filter(|s| s.specials_group.as_deref() == Some(group))
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!("Specials group   ·   {group}   ·   {members}");
    ui.add(Label::new(caption(&text).color(TEAL)).truncate())
        .on_hover_text(text);
}

impl Catalogue {
    pub(super) fn stores(&mut self, ui: &mut Ui, add: bool) {
        let query = self.search.trim().to_lowercase();
        let stores = &mut self.draft.stores;
        if add {
            let id = stores
                .iter()
                .map(|s| s.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            stores.push(Store::new(id, ""));
        }
        let groups: BTreeSet<_> = stores
            .iter()
            .filter_map(|s| s.specials_group.clone())
            .collect();
        let mut remove = None;
        let count = stores.len();
        ui.horizontal(|ui| {
            ui.allocate_ui(vec2(304., 18.), |ui| ui.label(caption("Store name")));
            ui.label(caption("Specials group"));
        });
        for (i, store) in stores.iter_mut().enumerate() {
            if !store.name.to_lowercase().contains(&query)
                && !store
                    .specials_group
                    .as_ref()
                    .is_some_and(|g| g.to_lowercase().contains(&query))
            {
                continue;
            }
            ui.push_id(("store", store.id), |ui| {
                ui.horizontal(|ui| {
                    name_field(
                        ui,
                        &mut store.name,
                        "Store name",
                        24,
                        296.,
                        add && i + 1 == count,
                    );
                    group_picker(ui, &mut store.specials_group, &groups, &mut self.new_group);
                    let used = self.draft.orders.keys().any(|&(s, _)| s == store.id);
                    if ui
                        .add_enabled(!used, Button::new("Remove"))
                        .on_disabled_hover_text("Clear this store’s orders before removing it.")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                })
            });
        }
        if let Some(i) = remove {
            self.draft.imports.clear_store(stores.remove(i).id);
        }
    }
}

fn group_picker(
    ui: &mut Ui,
    selected: &mut Option<String>,
    groups: &BTreeSet<String>,
    new: &mut String,
) {
    let label = selected.as_deref().unwrap_or(Store::STORE_ONLY).to_owned();
    ComboBox::from_id_salt("specials group")
        .width(218.)
        .truncate()
        .selected_text(&label)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            if ui
                .selectable_value(selected, None, Store::STORE_ONLY)
                .clicked()
            {
                new.clear();
                ui.close();
            }
            for group in groups {
                if ui
                    .selectable_value(selected, Some(group.clone()), group)
                    .clicked()
                {
                    new.clear();
                    ui.close();
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                let field = ui.add(
                    TextEdit::singleline(new)
                        .hint_text("New group name")
                        .desired_width(155.)
                        .char_limit(24),
                );
                let name = new.trim();
                let valid = !name.is_empty()
                    && !name.eq_ignore_ascii_case(Store::STORE_ONLY)
                    && !groups
                        .iter()
                        .any(|g| g.to_lowercase() == name.to_lowercase());
                let create = ui
                    .add_enabled(valid, Button::new("Create"))
                    .on_disabled_hover_text("Enter a new group name or select an existing group.");
                if create.clicked()
                    || (valid && field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                {
                    *selected = Some(name.to_owned());
                    new.clear();
                    ui.close();
                }
            });
        })
        .response
        .on_hover_text(label);
}
