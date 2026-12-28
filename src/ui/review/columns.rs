mod canvas;
mod preview;
mod selection;
mod worker;

use self::{
    canvas::Canvas,
    selection::{Field, Selection},
    worker::{ResultPage, Worker},
};
use crate::{
    import::{
        Draft, ParsedOrder, product_names,
        scan::{Page, guided},
    },
    model::Product,
    ui::theme::*,
};
use eframe::egui::{Align, Button, Id, Layout, TextEdit, Ui, vec2};
use std::sync::atomic::Ordering;

pub(super) enum Action {
    Stay,
    Back(u8),
    Use(ParsedOrder),
}

pub(super) struct Picker {
    page: usize,
    turns: u8,
    canvas: Option<Canvas>,
    selection: Selection,
    worker: Option<Worker>,
    preview: Option<ParsedOrder>,
    pub error: Option<String>,
}

impl Picker {
    pub fn new(page: usize, turns: u8, source: &Page) -> Self {
        let mut picker = Self {
            page,
            turns,
            canvas: None,
            selection: Selection::new(),
            worker: None,
            preview: None,
            error: None,
        };
        picker.prepare(source);
        picker
    }

    fn prepare(&mut self, source: &Page) {
        self.canvas = None;
        self.error = None;
        self.selection = Selection::new();
        let page = source.clone();
        let turns = self.turns;
        match Worker::start(move |_| guided::prepare(&page, turns).map(ResultPage::Prepared)) {
            Ok(task) => self.worker = Some(task),
            Err(error) => self.error = Some(error),
        }
    }

    fn poll(&mut self, ui: &Ui) {
        let Some(result) = self.worker.as_ref().and_then(|w| w.poll(ui.ctx())) else {
            return;
        };
        self.worker = None;
        match result {
            Ok(ResultPage::Prepared(sheet)) => self.canvas = Some(Canvas::new(ui.ctx(), sheet)),
            Ok(ResultPage::Scanned(order)) => self.preview = Some(order),
            Err(error) => self.error = Some(error),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, draft: &Draft, products: &[Product]) -> Action {
        self.poll(ui);
        if self.toolbar(ui, &draft.pages[self.page]) {
            return Action::Back(self.turns);
        }
        let Some(canvas) = &mut self.canvas else {
            if let Some(error) = &self.error {
                ui.colored_label(ERROR, error);
                if ui.button("Try again").clicked() {
                    self.prepare(&draft.pages[self.page]);
                }
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Finding the table lines…");
                });
            }
            return Action::Stay;
        };
        let hint = if self.preview.is_some() {
            "Check the marked cells. Amber cells need a quantity. Grey cells will be skipped."
        } else if self.worker.is_some() {
            "Reading product names and handwritten quantities…"
        } else {
            match self.selection.field {
                Some(Field::Product) if canvas.sheet.x.len() < 2 || canvas.sheet.y.len() < 2 => {
                    "Drag around Product from the first item to the last. Leave out the heading."
                }
                Some(Field::Product) => {
                    "Click the Product column, or drag around the product names from the first item to the last."
                }
                Some(Field::Order) => {
                    "Click Order or drag across its width. Leave the Need column out."
                }
                Some(Field::Special) => {
                    "Click Special or drag across its width. Use this for special flags only."
                }
                None => {
                    "Check the highlighted rows. Add a group for each extra Product and Order pair on this page."
                }
            }
        };
        ui.label(caption(hint));
        let side = (ui.available_width() * 0.32).clamp(280., 365.);
        let image = vec2(
            ui.available_width() - side - ui.spacing().item_spacing.x,
            ui.available_height(),
        );
        let mut use_scan = false;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(image, Layout::top_down(Align::Min), |ui| {
                ui.set_min_size(image);
                if self.worker.is_some() {
                    ui.disable();
                }
                match canvas.show(ui, &mut self.selection, self.preview.as_ref()) {
                    Ok(true) => self.error = None,
                    Err(message) => self.error = Some(message),
                    Ok(false) => {}
                }
            });
            ui.allocate_ui_with_layout(vec2(side, image.y), Layout::top_down(Align::Min), |ui| {
                ui.set_width(side);
                ui.set_height(image.y);
                if let Some(order) = &self.preview {
                    let manual = draft
                        .rows
                        .iter()
                        .filter(|r| r.source.manual_page == Some(self.page))
                        .count();
                    let (change, accept) = preview::show(ui, canvas, order, manual);
                    if change {
                        self.preview = None;
                        canvas.highlight = None;
                        canvas.center = false;
                    }
                    use_scan = accept;
                } else if self.worker.is_some() {
                    ui.spinner();
                    if ui.button("Cancel scan").clicked() {
                        self.worker = None;
                    }
                } else if let Some(blocks) =
                    edit(ui, &mut self.selection, &canvas.sheet, &mut self.error)
                {
                    let sheet = canvas.sheet.clone();
                    let names = product_names(products);
                    self.error = None;
                    match Worker::start(move |cancel| {
                        guided::rescan(&sheet, &blocks, &names, || cancel.load(Ordering::Relaxed))
                            .map(ResultPage::Scanned)
                    }) {
                        Ok(worker) => {
                            self.worker = Some(worker);
                            ui.ctx().request_repaint();
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            });
        });
        if use_scan && let Some(order) = self.preview.take() {
            return Action::Use(order);
        }
        Action::Stay
    }

    fn toolbar(&mut self, ui: &mut Ui, page: &Page) -> bool {
        ui.horizontal(|ui| {
            ui.heading(if self.preview.is_some() {
                "Check scan"
            } else {
                "Select columns"
            });
            ui.label(caption(format!("Page {}", self.page + 1)));
            if self.preview.is_none() && self.canvas.is_some() {
                let enabled = self.worker.is_none()
                    && self
                        .selection
                        .groups
                        .iter()
                        .all(|g| g.area(Field::Product).is_none());
                for (button, turn) in [("Rotate left", 3), ("Rotate right", 1)] {
                    if ui
                        .add_enabled(enabled, Button::new(button))
                        .on_disabled_hover_text("Clear the selected groups before rotating.")
                        .clicked()
                    {
                        self.turns = (self.turns + turn) % 4;
                        self.prepare(page);
                        break;
                    }
                }
            }
            if let Some(canvas) = &mut self.canvas {
                if ui.add_enabled(canvas.zoom > 1., Button::new("−")).clicked() {
                    canvas.zoom = (canvas.zoom - 0.5).max(1.);
                }
                ui.label(caption(format!("{:.0}%", canvas.zoom * 100.)));
                if ui.add_enabled(canvas.zoom < 6., Button::new("+")).clicked() {
                    canvas.zoom += 0.5;
                }
                if ui.button("Fit page").clicked() {
                    canvas.zoom = 1.;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.button("Back to entry").clicked()
            })
            .inner
        })
        .inner
    }
}

fn edit(
    ui: &mut Ui,
    selection: &mut Selection,
    sheet: &guided::Sheet,
    error: &mut Option<String>,
) -> Option<Vec<guided::Block>> {
    let count = selection.groups.len();
    let mut changed = false;
    let mut valid = selection.blocks(sheet);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        ui.label(strong(
            format!("Group {} / {count}", selection.index + 1),
            16.,
        ));
        if ui
            .add_enabled(selection.index > 0, Button::new("‹"))
            .on_hover_text("Previous group")
            .clicked()
        {
            selection.switch(selection.index - 1);
            changed = true;
        }
        if ui
            .add_enabled(selection.index + 1 < count, Button::new("›"))
            .on_hover_text("Next group")
            .clicked()
        {
            selection.switch(selection.index + 1);
            changed = true;
        }
        if ui
            .add_enabled(valid.is_ok(), Button::new("+ Group"))
            .clicked()
        {
            selection.add();
            changed = true;
        }
    });
    let group = &mut selection.groups[selection.index];
    let has_product = group.area(Field::Product).is_some();
    for (field, title) in [
        (Field::Product, "Product"),
        (Field::Order, "Order"),
        (Field::Special, "Special"),
    ] {
        ui.horizontal(|ui| {
            let active = selection.field == Some(field);
            let color = field.color();
            let mut button = Button::new(strong(title, 15.).color(color)).min_size(vec2(124., 35.));
            if active {
                button = button.fill(color.gamma_multiply(0.1)).stroke((1.5, color));
            }
            if ui
                .add_enabled(has_product || field == Field::Product, button)
                .clicked()
            {
                selection.field = Some(field);
                changed = true;
            }
            if field == Field::Special && group.area(field).is_some() {
                if ui.button("Clear column").clicked() {
                    group.clear_special();
                    selection.field = group.area(Field::Order).is_none().then_some(Field::Order);
                    changed = true;
                }
            } else if active {
                ui.label(strong("Choose on page", 13.).color(color));
            } else if group.area(field).is_some() {
                ui.label(caption("Selected").color(color));
            } else {
                ui.label(caption(if field == Field::Special {
                    "Optional"
                } else {
                    "Required"
                }));
            }
        });
    }
    if group.drawn {
        ui.label(caption("Rows cover your Product selection."));
    } else if sheet.y.len() > 2
        && ui
            .checkbox(&mut group.skip_heading, "Skip first row (headings)")
            .changed()
    {
        group.detected_rows(sheet);
        changed = true;
    }
    let clear_group = ui
        .horizontal(|ui| {
            ui.label(caption("Rows"));
            changed |= ui
                .add_enabled(
                    has_product,
                    TextEdit::singleline(&mut group.rows)
                        .id(Id::new(("selected row count", selection.index)))
                        .desired_width(45.)
                        .char_limit(4)
                        .horizontal_align(Align::Center),
                )
                .changed();
            let clear = if count == 1 {
                "Clear group"
            } else {
                "Remove group"
            };
            ui.add_enabled(has_product || count > 1, Button::new(clear))
                .clicked()
        })
        .inner;
    if clear_group {
        selection.remove();
        changed = true;
    }
    if changed {
        *error = None;
        valid = selection.blocks(sheet);
    }
    ui.separator();
    let run = ui
        .add_enabled(valid.is_ok(), primary("Scan again"))
        .clicked();
    if let Some(message) = error {
        ui.colored_label(ERROR, message.as_str());
    } else if let Err(problem) = &valid {
        ui.label(caption(problem).color(AMBER));
    } else {
        ui.label(caption(
            "Check the first and last rows in each group. Select Special where shown.",
        ));
    }
    if run { valid.ok() } else { None }
}
