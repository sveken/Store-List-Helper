use super::name_field;
use crate::model::{List, ListKind, MarkerStyle, Product, TotalColumn, Workspace};
use crate::ui::theme::*;
use eframe::egui::{self, Align, Button, ComboBox, Layout, ScrollArea, TextEdit, Ui, vec2};
use std::time::{SystemTime, UNIX_EPOCH};

pub(in crate::ui) fn membership_names(lists: &[List], ids: &[i64]) -> String {
    lists
        .iter()
        .filter(|list| ids.contains(&list.id))
        .map(|list| list.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

pub(in crate::ui) fn membership_picker(ui: &mut Ui, lists: &[List], ids: &mut Vec<i64>) {
    let names = membership_names(lists, ids);
    let label = if ids.len() == 1 {
        names.clone()
    } else {
        format!("{} packing lists", ids.len())
    };
    ComboBox::from_id_salt("memberships")
        .width(168.)
        .truncate()
        .selected_text(label)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(225.);
            ui.set_max_width(330.);
            for list in lists.iter().filter(|l| !l.is_totals()) {
                ui.horizontal(|ui| {
                    ui.allocate_ui(vec2(ui.available_width() - 64., 30.), |ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        toggle(
                            ui,
                            ids,
                            list.id,
                            &list.name,
                            "Select another list before unticking this one.",
                        );
                    })
                    .response
                    .on_hover_text(&list.name);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .small_button("Only")
                            .on_hover_text("Move this product to this list only")
                            .clicked()
                        {
                            *ids = vec![list.id];
                            ui.close();
                        }
                    });
                });
            }
        })
        .response
        .on_hover_text(names);
}

fn toggle<T: Copy + Eq>(ui: &mut Ui, items: &mut Vec<T>, value: T, label: &str, last: &str) {
    let mut checked = items.contains(&value);
    if ui
        .add_enabled(
            !checked || items.len() > 1,
            egui::Checkbox::new(&mut checked, label),
        )
        .on_disabled_hover_text(last)
        .changed()
    {
        if checked {
            items.push(value);
        } else {
            items.retain(|&item| item != value);
        }
    }
}

#[derive(Default)]
pub(super) struct ListManager {
    selected: usize,
    search: String,
    included_only: bool,
    focus_name: bool,
    scroll_to_selected: bool,
}

impl ListManager {
    pub(super) fn select(&mut self, index: usize) {
        *self = Self {
            selected: index,
            ..Self::default()
        };
    }

    fn add(&mut self, data: &mut Workspace, totals: bool) {
        // Print preferences and historical days can outlive a removed list.
        // Keep new IDs separate from the sequential IDs of an imported template.
        let mut id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        id = id.max(1);
        while data.list(id).is_some() {
            id += 1;
        }
        let list = if totals {
            List::totals(id, "", data.packing_lists().map(|l| l.id).collect())
        } else {
            List::packing(id, "", false)
        };
        self.select(data.lists.len());
        data.lists.push(list);
        self.focus_name = true;
        self.scroll_to_selected = true;
    }

    pub(super) fn show(&mut self, ui: &mut Ui, data: &mut Workspace) {
        ui.separator();
        let height = (ui.ctx().content_rect().height() - 260.).clamp(290., 460.);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), height),
            Layout::left_to_right(Align::Min),
            |ui| {
                ui.allocate_ui_with_layout(
                    vec2(221., height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(221.);
                        self.sidebar(ui, data, height);
                    },
                );
                ui.separator();
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(ui.available_width());
                        let id = data.lists[self.selected].id;
                        ui.push_id(id, |ui| self.edit(ui, data));
                    },
                );
            },
        );
    }

    fn sidebar(&mut self, ui: &mut Ui, data: &mut Workspace, height: f32) {
        ui.label(strong("Print order", 15.));
        ScrollArea::vertical()
            .id_salt("lists")
            .max_height(height - 115.)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (index, list) in data.lists.iter().enumerate() {
                    let selected = index == self.selected;
                    let name = if list.name.is_empty() {
                        "Untitled"
                    } else {
                        &list.name
                    };
                    let mut button =
                        Button::new(strong(name, 14.).color(if selected { TEAL } else { INK }))
                            .min_size(vec2(ui.available_width() - 6., 36.))
                            .truncate();
                    if selected {
                        button = button.fill(TINT).stroke((1., TEAL));
                    }
                    let response = ui.add(button).on_hover_text(name);
                    if response.clicked() {
                        self.select(index);
                    }
                    if selected && self.scroll_to_selected {
                        response.scroll_to_me(Some(Align::Center));
                        self.scroll_to_selected = false;
                    }
                }
            });
        if ui
            .add_sized(
                vec2(ui.available_width(), 32.),
                Button::new("+ Packing list"),
            )
            .clicked()
        {
            self.add(data, false);
        }
        if ui
            .add_sized(
                vec2(ui.available_width(), 32.),
                Button::new("+ Totals list"),
            )
            .clicked()
        {
            self.add(data, true);
        }
    }

    fn edit(&mut self, ui: &mut Ui, data: &mut Workspace) {
        let index = self.selected;
        let list = &data.lists[index];
        let id = list.id;
        let count = data.products.iter().filter(|p| list.includes(p)).count();
        let kind = if list.is_totals() {
            "Totals"
        } else {
            "Packing"
        };
        let mut move_to = index;
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.label(strong(format!("{kind}  ·  {count} products"), 15.).color(TEAL));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let blocker = data.removal_blocker(id);
                remove = ui
                    .add_enabled(blocker.is_none(), Button::new("Remove"))
                    .on_disabled_hover_text(blocker.unwrap_or_default())
                    .on_hover_text(
                        "Remove the list when you save. Products and orders stay in the catalogue.",
                    )
                    .clicked();
                if ui
                    .add_enabled(index + 1 < data.lists.len(), Button::new("Down"))
                    .clicked()
                {
                    move_to = index + 1;
                }
                if ui.add_enabled(index > 0, Button::new("Up")).clicked() {
                    move_to = index - 1;
                }
            });
        });
        if remove {
            match data.remove_list(id) {
                Ok(()) => self.select(index.min(data.lists.len() - 1)),
                Err(message) => {
                    ui.colored_label(ERROR, message);
                }
            }
            return;
        }
        if index != move_to {
            data.lists.swap(index, move_to);
            self.selected = move_to;
            self.scroll_to_selected = true;
        }
        let list = &mut data.lists[self.selected];
        ui.horizontal(|ui| {
            ui.label(caption("Name"));
            name_field(
                ui,
                &mut list.name,
                "List name",
                40,
                ui.available_width() - 10.,
                std::mem::take(&mut self.focus_name),
            );
        });
        match &mut list.kind {
            ListKind::Packing {
                shortage,
                special_marker,
                marker_style,
            } => {
                marker_controls(ui, special_marker, marker_style);
                ui.checkbox(shortage, "Include a blank Short column after the stores");
                ui.separator();
                self.products(ui, &mut data.products, id);
            }
            ListKind::Totals { .. } => totals(ui, data, self.selected),
        }
    }

    fn products(&mut self, ui: &mut Ui, products: &mut [Product], id: i64) {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.search)
                    .desired_width(190.)
                    .hint_text("Search products"),
            );
            ui.checkbox(&mut self.included_only, "On this list");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let query = self.search.trim().to_lowercase();
                if ui
                    .add_enabled(
                        !self.included_only
                            && products.iter().any(|p| {
                                !p.lists.contains(&id) && p.name.to_lowercase().contains(&query)
                            }),
                        Button::new("Add all shown"),
                    )
                    .clicked()
                {
                    for product in &mut *products {
                        if !product.lists.contains(&id)
                            && product.name.to_lowercase().contains(&query)
                        {
                            product.lists.push(id);
                        }
                    }
                }
            });
        });
        ui.label(caption(
            "Products can be on several lists. Tick a new list before removing the last one.",
        ));
        let query = self.search.trim().to_lowercase();
        ScrollArea::vertical()
            .id_salt(("members", &query, self.included_only))
            .max_height(ui.available_height().max(64.))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut any = false;
                ui.spacing_mut().item_spacing.y = 1.;
                for p in products {
                    if (!self.included_only || p.lists.contains(&id))
                        && p.name.to_lowercase().contains(&query)
                    {
                        any = true;
                        ui.push_id(p.id, |ui| {
                            toggle(
                                ui,
                                &mut p.lists,
                                id,
                                &p.name,
                                "Assign this product to another packing list first.",
                            )
                        });
                    }
                }
                if !any {
                    ui.label(caption(if self.included_only {
                        "No matching products on this list."
                    } else {
                        "No matches. Add new products in Products."
                    }));
                }
            });
    }
}

fn marker_controls(ui: &mut Ui, marker: &mut String, style: &mut MarkerStyle) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        ui.label(caption("Special marker"));
        ui.add(
            TextEdit::singleline(marker)
                .char_limit(4)
                .desired_width(60.),
        )
        .on_hover_text("Use 1–4 letters or the symbols * # ! +");
        ui.checkbox(&mut style.italic, "Italic");
        ui.checkbox(&mut style.bold, "Bold");
        ui.checkbox(&mut style.highlight, "Yellow highlight")
            .on_hover_text("Highlight the quantity and marker together on this packing list.");
        if !marker.is_empty() {
            let mut example = egui::text::LayoutJob::default();
            let mut format = egui::TextFormat {
                font_id: egui::FontId::proportional(15.),
                color: INK,
                ..Default::default()
            };
            example.append("4 ", 0., format.clone());
            format.italics = style.italic;
            if style.bold {
                format.font_id = semibold(15.);
            }
            example.append(marker, 0., format);
            let [r, g, b] = crate::report::SPECIAL_YELLOW;
            let fill = if style.highlight {
                egui::Color32::from_rgb(r, g, b)
            } else {
                egui::Color32::TRANSPARENT
            };
            egui::Frame::new()
                .fill(fill)
                .inner_margin(egui::Margin::symmetric(6, 3))
                .show(ui, |ui| ui.label(example));
        }
    });
}

fn totals(ui: &mut Ui, data: &mut Workspace, index: usize) {
    let packing = data
        .packing_lists()
        .map(|l| (l.id, l.name.clone()))
        .collect::<Vec<_>>();
    let ListKind::Totals { sources, columns } = &mut data.lists[index].kind else {
        return;
    };
    ui.label(strong("Printed columns", 15.));
    ui.horizontal(|ui| {
        for col in TotalColumn::ALL {
            let text = if col == TotalColumn::Regular {
                "Regular (Quantity)"
            } else {
                col.label()
            };
            toggle(ui, columns, col, text, "Keep at least one printed column.");
        }
    });
    columns.sort_by_key(|col| *col as u8);
    ui.separator();
    ui.label(strong("Include products from", 15.));
    ui.label(caption(
        "Each product counts once, even when it appears on several packing lists.",
    ));
    ScrollArea::vertical()
        .id_salt("sources")
        .max_height(ui.available_height().max(65.))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (id, name) in packing {
                toggle(ui, sources, id, &name, "Choose at least one packing list.");
            }
        });
}
