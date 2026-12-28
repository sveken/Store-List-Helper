use crate::{
    import::{Choice, Draft, MAX_LINES, Row},
    model::{Product, Workspace},
    ui::{quantity, theme::*},
};
use eframe::egui::{
    Align, Align2, Checkbox, Id, Label, Layout, Rect, ScrollArea, Sense, TextEdit, Ui, UiBuilder,
    pos2, vec2,
};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct ManualEntry {
    search: String,
    entered_only: bool,
    invalid: Option<i64>,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct PageEdit {
    pub changed: bool,
    pub finished: bool,
}

pub(super) fn field_id(file: usize, page: usize, product: i64) -> Id {
    Id::new(("manual scan quantity", file, page, product))
}

impl ManualEntry {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        file: usize,
        page: usize,
        data: &mut Workspace,
        focus: Option<usize>,
    ) -> PageEdit {
        let shared = data.imports.pending[file]
            .store
            .map(|store| data.shared_specials(store))
            .unwrap_or_default();
        let draft = &mut data.imports.pending[file];
        let products = &data.products;
        ui.horizontal(|ui| {
            ui.label(strong("Manual entry", 17.0));
            ui.checkbox(&mut self.entered_only, "Entered only");
        });
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.search)
                    .desired_width(ui.available_width() - 70.)
                    .hint_text("Search catalogue"),
            );
            if ui.button("Clear").clicked() {
                self.search.clear();
            }
        });
        let mut entered = HashMap::new();
        for row in &draft.rows {
            if row.source.manual_page == Some(page)
                && let Choice::Product(id) = row.choice
            {
                entered.entry(id).or_insert(row);
            }
        }
        let query = self.search.trim().to_lowercase();
        let visible = products
            .iter()
            .filter(|p| {
                (!self.entered_only || entered.contains_key(&p.id))
                    && p.name.to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        let field = |product| field_id(file, page, product);
        let target = self
            .invalid
            .take()
            .map(field)
            .or_else(|| {
                focus.and_then(|i| {
                    let Choice::Product(product) = draft.rows.get(i)?.choice else {
                        return None;
                    };
                    Some(field(product))
                })
            })
            .or_else(|| quantity::next(ui, visible.iter().map(|p| field(p.id))));

        let full = draft.rows.len() >= MAX_LINES;
        let columns = Columns::heading(ui, shared);
        let mut edits = Vec::new();
        ScrollArea::vertical()
            .id_salt(("page products", file, page, &query, self.entered_only))
            .auto_shrink([false, false])
            .max_height((ui.available_height() - 114.).max(55.))
            .show(ui, |ui| {
                if visible.is_empty() {
                    ui.label(caption("No products match this filter."));
                }
                ui.spacing_mut().item_spacing.y = 0.;
                for product in visible {
                    let id = field(product.id);
                    let row = entered.get(&product.id).copied();
                    if let Some((value, special)) =
                        columns.row(ui, id, product, row, target == Some(id), full)
                    {
                        edits.push((product, value, special));
                    }
                }
            });
        let mut result = PageEdit::default();
        for (product, value, special) in edits {
            match draft.set_manual_item(page, product, value, special) {
                Ok(()) => {
                    result.changed = true;
                    self.error = None;
                }
                Err(error) => self.error = Some(error),
            }
        }
        self.footer(ui, page, draft, &mut result);
        result
    }

    fn footer(&mut self, ui: &mut Ui, page: usize, draft: &mut Draft, result: &mut PageEdit) {
        let lines = draft
            .rows
            .iter()
            .filter(|r| r.source.manual_page == Some(page) && r.choice != Choice::Skip);
        let count = lines.clone().count();
        let total: u64 = lines.filter_map(|r| r.quantity()).map(u64::from).sum();
        ui.label(strong(
            format!("{}   ·   {}", line_count(count), pack_count(total)),
            14.,
        ));
        if let Some(error) = &self.error {
            ui.colored_label(ERROR, error);
        } else if draft.rows.len() >= MAX_LINES {
            ui.colored_label(AMBER, "2,000 lines reached. Clear an entry to add another.");
        } else {
            ui.label(caption("Enter moves down. Clear a quantity to remove it."));
        }
        if draft.page_reviewed(page) {
            ui.label(strong("Page checked", 15.).color(TEAL));
        } else {
            let action = if count == 0 {
                "No orders on this page"
            } else {
                "Finish page"
            };
            if ui.add(primary(action)).clicked() {
                match draft.finish_manual_page(page) {
                    Ok(()) => {
                        result.changed = true;
                        result.finished = true;
                    }
                    Err(error) => {
                        self.error = Some(error);
                        // A search can hide the field that prevents finishing.
                        self.search.clear();
                        self.invalid = draft.rows.iter().find_map(|row| {
                            let Choice::Product(id) = row.choice else {
                                return None;
                            };
                            (row.source.manual_page == Some(page) && row.quantity().is_none())
                                .then_some(id)
                        });
                    }
                }
            }
        }
    }
}

struct Columns {
    order: f32,
    special: f32,
    shared: HashSet<i64>,
}

impl Columns {
    fn heading(ui: &mut Ui, shared: HashSet<i64>) -> Self {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::hover());
        ui.painter().rect_filled(rect, 4, CANVAS);
        let columns = Self {
            order: rect.right() - 103.,
            special: rect.right() - 39.,
            shared,
        };
        for (label, x, align) in [
            ("Product", rect.left() + 5., Align2::LEFT_CENTER),
            ("Order", columns.order, Align2::CENTER_CENTER),
            ("Special", columns.special, Align2::CENTER_CENTER),
        ] {
            ui.painter()
                .text(pos2(x, rect.center().y), align, label, semibold(13.), MUTED);
        }
        columns
    }

    fn row(
        &self,
        ui: &mut Ui,
        id: Id,
        product: &Product,
        row: Option<&Row>,
        focus: bool,
        full: bool,
    ) -> Option<(String, Option<bool>)> {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
        if !ui.is_rect_visible(rect) && !focus && !ui.memory(|m| m.has_focus(id)) {
            return None;
        }
        if let Some(row) = row {
            let color = if row.quantity().is_some() {
                TINT
            } else {
                WARNING_BG
            };
            ui.painter().rect_filled(rect, 0, color);
        }
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), (1., LINE));
        let y = rect.center().y;
        let name = Rect::from_min_max(
            rect.min + vec2(5., 0.),
            pos2(self.order - 37., rect.bottom()),
        );
        ui.new_child(
            UiBuilder::new()
                .max_rect(name)
                .layout(Layout::left_to_right(Align::Center)),
        )
        .add(Label::new(&product.name).truncate())
        .on_hover_text(&product.name);

        let mut value = row.map(|r| r.quantity.clone()).unwrap_or_default();
        let shared = self.shared.contains(&product.id);
        let mut special = row.map_or(shared, |r| r.on_special(shared));
        let mut cells = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
        if full && row.is_none() {
            cells.disable();
        }
        let response = cells.place(
            Rect::from_center_size(pos2(self.order, y), vec2(62., 30.)),
            TextEdit::singleline(&mut value)
                .id(id)
                .char_limit(32)
                .horizontal_align(Align::Center)
                .vertical_align(Align::Center),
        );
        quantity::select(&response, focus, &value);
        if value.is_empty() {
            cells.disable();
        }
        let mark = cells.place(
            Rect::from_center_size(pos2(self.special, y), vec2(26., 26.)),
            Checkbox::without_text(&mut special),
        );
        (response.changed() || mark.changed()).then_some((value, mark.changed().then_some(special)))
    }
}
