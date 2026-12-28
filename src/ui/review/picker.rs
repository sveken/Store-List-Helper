use super::ReviewUi;
use crate::ui::theme::*;
use crate::{
    import::{Choice, Scope, normalized},
    model::{Product, Workspace},
};
use eframe::egui::{self, Align, Button, Context, Layout, ScrollArea, TextEdit, vec2};

pub(in crate::ui) struct Picker {
    file: usize,
    row: usize,
    ranked: Vec<i64>,
    suggested: Option<i64>,
    scope: Scope,
    search: String,
    new_name: String,
    lists: Vec<i64>,
    error: Option<String>,
}

impl Picker {
    pub fn new(data: &Workspace, file: usize, row: usize, suggested: Option<i64>) -> Self {
        let draft = &data.imports.pending[file];
        let source = &draft.rows[row];
        let suggested = if source.source.manual_page.is_some() {
            None
        } else {
            suggested.or_else(|| data.imports.suggestion(&source.source))
        };
        let mut ranked = source.ranked_products(&data.products);
        ranked.sort_by_key(|id| Some(*id) != suggested);
        Self {
            file,
            row,
            ranked,
            suggested,
            scope: draft.scope(source),
            search: String::new(),
            new_name: source.source.name.clone(),
            lists: vec![data.packing_lists().next().unwrap().id],
            error: None,
        }
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        data: &mut Workspace,
        review: &mut ReviewUi,
    ) -> (bool, bool) {
        let mut choose = None;
        let mut cancel = false;
        let mut create = false;
        let draft = &data.imports.pending[self.file];
        let row = &draft.rows[self.row];
        let manual = row.source.manual_page.is_some();
        let modal = egui::Modal::new("choose product".into())
            .frame(card())
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.heading("Match a product");
                if let Some(scan) = &row.source.scan {
                    let rect = egui::Rect::from_min_size(ui.cursor().min, vec2(520., 45.));
                    review.photos.strip(ui, &draft.pages, scan, rect, None);
                }
                let details = [&row.source.name, &row.source.code, &row.source.size]
                    .into_iter()
                    .map(String::as_str)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("   ·   ");
                if !details.is_empty() {
                    ui.add(egui::Label::new(strong(&details, 16.0).color(TEAL)).truncate())
                        .on_hover_text(super::source_hint(&details, &row.source.retry_name));
                }
                ui.horizontal(|ui| {
                    ui.label(caption("Use this match"));
                    ui.selectable_value(&mut self.scope, Scope::Once, "Once");
                    ui.add_enabled_ui(!manual && !row.source.name.trim().is_empty(), |ui| {
                        ui.selectable_value(&mut self.scope, Scope::Store, "This store");
                        ui.selectable_value(&mut self.scope, Scope::All, "All stores");
                    });
                });
                ui.label(caption(if manual {
                    "Manual entries only affect this line."
                } else if row.source.name.trim().is_empty() {
                    "The source name is unreadable. Choose a product for this line only."
                } else if self.scope == Scope::Once {
                    "Check the pack size. Choosing a product here affects this line only."
                } else {
                    "Apply saves the name, code and size locally. Store rules take priority."
                }));
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .desired_width(f32::INFINITY)
                        .hint_text("Search catalogue"),
                );
                let query = normalized(&self.search);
                ScrollArea::vertical()
                    .id_salt(("picker", self.file, self.row, &query))
                    .auto_shrink([false, false])
                    .max_height(
                        (ctx.content_rect().height()
                            - if row.source.scan.is_some() {
                                508.
                            } else {
                                460.
                            })
                        .clamp(72.0, 295.0),
                    )
                    .show(ui, |ui| {
                        for id in &self.ranked {
                            let Some(product) = data.products.iter().find(|p| p.id == *id) else {
                                continue;
                            };
                            if normalized(&product.name).contains(&query)
                                && ui
                                    .add_sized(
                                        vec2(ui.available_width(), 31.0),
                                        Button::new(if Some(*id) == self.suggested {
                                            strong(
                                                format!("Suggested    ·    {}", product.name),
                                                14.,
                                            )
                                            .color(TEAL)
                                        } else {
                                            strong(&product.name, 14.)
                                        })
                                        .truncate(),
                                    )
                                    .clicked()
                            {
                                choose = Some(Choice::Product(*id));
                            }
                        }
                    });
                ui.separator();
                ui.collapsing("Add a new catalogue product", |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.new_name)
                                .desired_width(247.0)
                                .hint_text("Product name"),
                        );
                        crate::ui::catalogue::membership_picker(ui, &data.lists, &mut self.lists);
                    });
                    create = ui.add(primary("Add and match")).clicked();
                    if let Some(error) = &self.error {
                        ui.colored_label(ERROR, error);
                    }
                });
                ui.horizontal(|ui| {
                    if !manual && ui.button("Use automatic match").clicked() {
                        choose = Some(Choice::Auto);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        cancel = ui.button("Cancel").clicked();
                    });
                });
            });
        if create {
            let id = data
                .products
                .iter()
                .map(|p| p.id)
                .max()
                .unwrap_or_default()
                .saturating_add(1);
            data.products.push(Product {
                id,
                name: self.new_name.trim().into(),
                lists: self.lists.clone(),
            });
            match data.validate() {
                Ok(()) => {
                    data.imports.recheck_scans();
                    choose = Some(Choice::Product(id));
                }
                Err(error) => {
                    data.products.pop();
                    self.error = Some(error);
                }
            }
        }
        if let Some(choice) = choose {
            let draft = &mut data.imports.pending[self.file];
            let row = &mut draft.rows[self.row];
            row.choice = choice;
            row.scope = Some(if matches!(choice, Choice::Product(_)) {
                self.scope
            } else {
                Scope::Once
            });
            draft.line_edited(self.row);
        }
        (
            cancel || modal.should_close() || choose.is_some(),
            choose.is_some(),
        )
    }
}
