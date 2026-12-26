use eframe::egui::{self, Align, Button, ComboBox, Context, Layout, ScrollArea, TextEdit, Ui};

mod lists;
#[cfg(test)]
mod tests;
use super::theme::*;
use crate::model::{Product, Store, Workspace};
use lists::ListManager;
pub(super) use lists::{membership_names, membership_picker};

pub struct Catalogue {
    draft: Workspace,
    section: Section,
    manager: ListManager,
    search: String,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Stores,
    Products,
    Lists,
    Matches,
}

impl Catalogue {
    pub fn new(data: &Workspace) -> Self {
        Self {
            draft: data.clone(),
            manager: ListManager::default(),
            section: if data.stores.is_empty() {
                Section::Stores
            } else {
                Section::Products
            },
            search: String::new(),
            error: None,
        }
    }

    pub fn lists(data: &Workspace) -> Self {
        Self {
            section: Section::Lists,
            ..Self::new(data)
        }
    }

    pub fn show(&mut self, ctx: &Context, data: &mut Workspace) -> (bool, bool) {
        let mut done = false;
        let mut changed = false;
        let response = egui::Modal::new("catalogue".into())
            .frame(card())
            .show(ctx, |ui| {
                ui.set_width(if self.section == Section::Lists {
                    760.0
                } else {
                    650.0
                });
                ui.heading("Catalogue");
                ui.horizontal(|ui| {
                    for (title, section) in [
                        ("Stores", Section::Stores),
                        ("Products", Section::Products),
                        ("List Manager", Section::Lists),
                        ("Saved matches", Section::Matches),
                    ] {
                        if tab(ui, title, self.section == section) {
                            self.section = section;
                            self.search.clear();
                            self.error = None;
                        }
                    }
                });
                ui.add_space(3.0);
                if self.section == Section::Lists {
                    self.manager.show(ui, &mut self.draft);
                } else {
                    self.entries(ui);
                }
                if let Some(message) = &self.error {
                    ui.colored_label(ERROR, message);
                }
                ui.separator();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Save catalogue")).clicked() {
                        match self.apply(data) {
                            Ok(saved) => {
                                changed = saved;
                                done = true;
                            }
                            Err(message) => self.error = Some(message),
                        }
                    }
                    done |= ui.button("Cancel").clicked();
                    ui.label(caption(format!(
                        "{} lists    {} products    {} stores",
                        self.draft.lists.len(),
                        self.draft.products.len(),
                        self.draft.stores.len()
                    )));
                });
            });
        (done || response.should_close(), changed)
    }

    fn apply(&mut self, data: &mut Workspace) -> Result<bool, String> {
        self.draft.validate()?;
        if self.draft == *data {
            return Ok(false);
        }
        // Membership and report settings cannot change how a scanned row is matched.
        if self.draft.stores != data.stores
            || self.draft.imports.aliases != data.imports.aliases
            || self
                .draft
                .products
                .iter()
                .map(|p| (p.id, &p.name))
                .ne(data.products.iter().map(|p| (p.id, &p.name)))
        {
            self.draft.imports.recheck_scans();
        }
        *data = std::mem::take(&mut self.draft);
        Ok(true)
    }

    fn entries(&mut self, ui: &mut Ui) {
        ui.label(caption(if self.section == Section::Matches {
            "Match the same name, code and size. A store’s own choice takes priority."
        } else {
            "Clear a product’s or store’s orders before removing it."
        }));
        ui.separator();
        let mut add = false;
        ui.horizontal(|ui| {
            if self.section != Section::Matches {
                add = ui
                    .button(if self.section == Section::Stores {
                        "+ Add store"
                    } else {
                        "+ Add product"
                    })
                    .clicked();
                if add {
                    self.search.clear();
                }
            }
            ui.add(
                TextEdit::singleline(&mut self.search)
                    .hint_text("Search")
                    .desired_width(228.),
            );
            if !self.search.is_empty() && ui.button("Clear").clicked() {
                self.search.clear();
            }
        });
        ScrollArea::vertical()
            .id_salt(("catalogue", self.section as u8, &self.search))
            .max_height((ui.ctx().content_rect().height() - 350.0).clamp(130.0, 450.0))
            .auto_shrink([false, false])
            .show(ui, |ui| match self.section {
                Section::Stores => self.stores(ui, add),
                Section::Products => self.products(ui, add),
                Section::Matches => self.matches(ui),
                Section::Lists => unreachable!(),
            });
    }

    fn stores(&mut self, ui: &mut Ui, add: bool) {
        let query = self.search.trim().to_lowercase();
        let stores = &mut self.draft.stores;
        if add {
            let id = stores
                .iter()
                .map(|s| s.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            stores.push(Store {
                id,
                name: String::new(),
            });
        }
        let mut remove = None;
        let count = stores.len();
        for (i, store) in stores.iter_mut().enumerate() {
            if !query.is_empty() && !store.name.to_lowercase().contains(&query) {
                continue;
            }
            ui.push_id(("store", store.id), |ui| {
                ui.horizontal(|ui| {
                    name_field(
                        ui,
                        &mut store.name,
                        "Store name",
                        24,
                        452.0,
                        add && i + 1 == count,
                    );
                    let used = self.draft.orders.keys().any(|&(s, _)| s == store.id);
                    if ui.add_enabled(!used, Button::new("Remove")).clicked() {
                        remove = Some(i);
                    }
                })
            });
        }
        if let Some(i) = remove {
            self.draft.imports.clear_store(stores.remove(i).id);
        }
    }

    fn products(&mut self, ui: &mut Ui, add: bool) {
        let query = self.search.trim().to_lowercase();
        let first = self.draft.packing_lists().next().unwrap().id;
        let products = &mut self.draft.products;
        if add {
            let id = products
                .iter()
                .map(|p| p.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            products.push(Product {
                id,
                name: String::new(),
                lists: vec![first],
            });
        }
        let mut remove = None;
        let count = products.len();
        for (i, product) in products.iter_mut().enumerate() {
            if !query.is_empty() && !product.name.to_lowercase().contains(&query) {
                continue;
            }
            ui.push_id(("product", product.id), |ui| {
                ui.horizontal(|ui| {
                    name_field(
                        ui,
                        &mut product.name,
                        "Product name",
                        64,
                        335.0,
                        add && i + 1 == count,
                    );
                    membership_picker(ui, &self.draft.lists, &mut product.lists);
                    let used = self.draft.orders.keys().any(|&(_, p)| p == product.id);
                    if ui.add_enabled(!used, Button::new("Remove")).clicked() {
                        remove = Some(i);
                    }
                })
            });
        }
        if let Some(i) = remove {
            self.draft.imports.clear_product(products.remove(i).id);
        }
    }

    fn matches(&mut self, ui: &mut Ui) {
        let query = self.search.trim().to_lowercase();
        let aliases = &mut self.draft.imports.aliases;
        if aliases.is_empty() {
            ui.label("No saved matches yet.");
            ui.label(caption("In Scan & fix, choose This store or All stores before selecting a product. Apply the order to save it."));
            return;
        }
        let mut remove = None;
        for (i, alias) in aliases.iter_mut().enumerate() {
            let product = self
                .draft
                .products
                .iter()
                .find(|p| p.id == alias.product)
                .map_or("", |p| p.name.as_str());
            let store = self
                .draft
                .stores
                .iter()
                .find(|s| Some(s.id) == alias.store)
                .map_or("All stores", |s| s.name.as_str());
            let source = [&alias.name, &alias.code, &alias.size]
                .into_iter()
                .map(String::as_str)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("   ·   ");
            if ![source.as_str(), product, store]
                .iter()
                .any(|s| s.to_lowercase().contains(&query))
            {
                continue;
            }
            ui.push_id(("match", i), |ui| {
                ui.add(egui::Label::new(strong(&source, 14.)).truncate())
                    .on_hover_text(&source);
                ui.horizontal(|ui| {
                    ComboBox::from_id_salt("target")
                        .width(300.)
                        .truncate()
                        .selected_text(product)
                        .show_ui(ui, |ui| {
                            for p in &self.draft.products {
                                ui.selectable_value(&mut alias.product, p.id, &p.name);
                            }
                        });
                    ComboBox::from_id_salt("scope")
                        .width(173.)
                        .truncate()
                        .selected_text(store)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut alias.store, None, "All stores");
                            for s in &self.draft.stores {
                                ui.selectable_value(&mut alias.store, Some(s.id), &s.name);
                            }
                        });
                    if ui.button("Forget").clicked() {
                        remove = Some(i);
                    }
                });
                ui.separator();
            });
        }
        if let Some(i) = remove {
            aliases.remove(i);
        }
    }
}

fn name_field(ui: &mut Ui, name: &mut String, hint: &str, limit: usize, width: f32, new: bool) {
    let field = ui.add(
        TextEdit::singleline(name)
            .hint_text(hint)
            .desired_width(width)
            .char_limit(limit),
    );
    if new {
        field.request_focus();
        field.scroll_to_me(Some(Align::Center));
    }
    if field.lost_focus() {
        *name = name.trim().to_owned();
    }
}
