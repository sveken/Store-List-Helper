use eframe::egui::{
    self, Align, ColorImage, Context, Layout, ScrollArea, TextureHandle, TextureOptions, Ui, vec2,
};

use super::theme::*;
use crate::{
    model::Workspace,
    report::{Layout as PrintLayout, Layouts, Pagination, PrintOptions, ProductColumns, Report},
    winprint,
};

pub(super) fn layout_summary(plan: Pagination) -> String {
    if plan.pages == 0 {
        return "No products".into();
    }
    let columns = if plan.columns == 1 {
        "1 column"
    } else {
        "2 columns"
    };
    let pages = if plan.pages == 1 { "page" } else { "pages" };
    format!("{columns}  ·  {} A4 {pages}", plan.pages)
}

pub struct Preview {
    list: i64,
    options: PrintOptions,
    index: usize,
    report: Report,
    image: Option<Result<TextureHandle, String>>,
}

impl Preview {
    pub fn new(data: &Workspace, layouts: Layouts) -> Self {
        let list = &data.lists[0];
        let options = PrintOptions {
            layouts,
            ..Default::default()
        };
        Self {
            list: list.id,
            report: list.report(data, &options),
            options,
            index: 0,
            image: None,
        }
    }

    pub fn list(&self) -> i64 {
        self.list
    }

    pub fn restore_layout(&mut self, layout: PrintLayout, data: &Workspace) {
        *self.options.layouts.get_mut(self.list) = layout;
        self.refresh(data);
    }

    pub fn options(&self) -> &PrintOptions {
        &self.options
    }

    pub fn refresh(&mut self, data: &Workspace) {
        let list = data.list(self.list).unwrap_or(&data.lists[0]);
        if list.id != self.list {
            self.list = list.id;
            self.index = 0;
        }
        self.report = list.report(data, &self.options);
        self.index = self.index.min(self.report.pages.len().saturating_sub(1));
        self.image = None;
    }

    fn texture(&mut self, ctx: &Context) -> &Result<TextureHandle, String> {
        const WIDTH: usize = 1470;
        self.image.get_or_insert_with(|| {
            let pixels = winprint::preview(&self.report.pages[self.index], WIDTH)?;
            let size = [WIDTH, pixels.len() / (4 * WIDTH)];
            let bitmap = ColorImage::from_rgba_unmultiplied(size, &pixels);
            let options =
                TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            Ok(ctx.load_texture("A4 preview", bitmap, options))
        })
    }

    /// Report an enlarge request and the previous layout if a preference changed.
    pub fn show(&mut self, ui: &mut Ui, data: &Workspace) -> (bool, Option<PrintLayout>) {
        let mut expand = false;
        ui.horizontal(|ui| {
            ui.label(strong("Print preview", 21.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                expand = ui
                    .add_enabled(!self.report.pages.is_empty(), egui::Button::new("Enlarge"))
                    .clicked();
                ui.label(caption(layout_summary(self.report.pagination)));
            });
        });
        let previous_list = self.list;
        let mut filters_changed = false;
        ui.horizontal_wrapped(|ui| {
            filters_changed |= ui.checkbox(&mut self.options.hide_unordered_products, "Hide unordered products")
                .on_hover_text("Print and export only products ordered by at least one store.").changed();
            filters_changed |= ui.checkbox(&mut self.options.hide_inactive_stores, "Hide empty stores")
                .on_hover_text("Show only stores that ordered from each list. Excel includes a tab for each store with any orders.").changed();
        });
        ui.separator();
        ui.horizontal(|ui| {
            if data.lists.len() <= 4
                && data
                    .lists
                    .iter()
                    .map(|l| l.name.chars().count() * 9 + 38)
                    .sum::<usize>() as f32
                    <= ui.available_width()
            {
                for list in &data.lists {
                    if tab(ui, &list.name, self.list == list.id) {
                        self.list = list.id;
                    }
                }
            } else {
                ui.label(caption("List"));
                egui::ComboBox::from_id_salt("preview-list")
                    .width(ui.available_width().min(420.0))
                    .truncate()
                    .selected_text(&data.list(self.list).unwrap().name)
                    .show_ui(ui, |ui| {
                        for list in &data.lists {
                            ui.selectable_value(&mut self.list, list.id, &list.name);
                        }
                    });
            }
        });
        let previous_layout = self.layout_controls(ui);
        if previous_list != self.list || filters_changed || previous_layout.is_some() {
            self.index = 0;
            self.refresh(data);
        }
        let plan = self.report.pagination;
        if self.options.layouts.get(self.list).fit && plan.pages > 0 {
            if plan.pages > 1 {
                ui.label(
                    caption(
                        "Extra pages keep this list readable. Check the filters and column layout.",
                    )
                    .color(ERROR),
                );
            } else if plan.rows > 60 {
                ui.label(caption("Small print. Turn off fitting for taller rows.").color(ERROR));
            }
        }
        ui.add_space(3.0);
        if self.report.pages.is_empty() {
            if !self.options.filtered() {
                ui.label("Add a store and products for this list in Catalogue.");
            } else {
                ui.label(
                    "Nothing to show for this list. Check the filters or choose another list.",
                );
            }
            return (false, previous_layout);
        }
        let size = ui.available_size();
        let pager = if self.report.pages.len() > 1 {
            44.0
        } else {
            0.0
        };
        let height = (size.y - pager).max(80.0);
        let width = (size.x - 22.0)
            .min((height - 18.0) * 210.0 / 297.0)
            .max(40.0);
        egui::Frame::new()
            .fill(CANVAS)
            .corner_radius(6)
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(
                    vec2(size.x, height),
                    Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        expand |= self.sheet(ui, width);
                    },
                );
            });
        if self.report.pages.len() > 1 {
            self.pager(ui);
        }
        (expand, previous_layout)
    }

    fn layout_controls(&mut self, ui: &mut Ui) -> Option<PrintLayout> {
        let layout = self.options.layouts.get_mut(self.list);
        let previous = *layout;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.checkbox(&mut layout.fit, "Fit to one A4 page")
                .on_hover_text(format!(
                    "Shrink rows for this list. Turn off for up to {} rows per column.",
                    layout.normal_rows()
                ));
            ui.separator();
            ui.label(caption("Product columns"));
            for (columns, label) in [
                (ProductColumns::Auto, "Auto"),
                (ProductColumns::One, "1"),
                (ProductColumns::Two, "2"),
            ] {
                if tab(ui, label, layout.columns == columns) {
                    layout.columns = columns;
                }
            }
            ui.add_space(6.0);
            ui.checkbox(&mut layout.hide_page_totals, "Hide page totals")
                .on_hover_text(
                    "Remove the bottom totals from this list and its Excel tab. Saved for future days.",
                );
        });
        (*layout != previous).then_some(previous)
    }

    fn sheet(&mut self, ui: &mut Ui, width: f32) -> bool {
        let size = vec2(width, width * 297.0 / 210.0);
        match self.texture(ui.ctx()) {
            Ok(texture) => {
                let image = egui::Image::new(texture)
                    .fit_to_exact_size(size)
                    .sense(egui::Sense::click());
                let response = ui
                    .add(image)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter()
                    .rect_stroke(response.rect, 0, (1.0, LINE), egui::StrokeKind::Outside);
                response.clicked()
            }
            Err(reason) => {
                ui.colored_label(ERROR, reason);
                false
            }
        }
    }

    fn pager(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.index > 0, egui::Button::new("Previous"))
                .clicked()
            {
                self.index -= 1;
                self.image = None;
            }
            ui.label(caption(format!(
                "Page {} of {}",
                self.index + 1,
                self.report.pages.len()
            )));
            if ui
                .add_enabled(
                    self.index + 1 < self.report.pages.len(),
                    egui::Button::new("Next"),
                )
                .clicked()
            {
                self.index += 1;
                self.image = None;
            }
        });
    }

    pub fn enlarged(&mut self, ctx: &Context, data: &Workspace) -> bool {
        let mut close = false;
        let id = "enlarged".into();
        let response = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(ctx.content_rect().height() - 56.0))
            .frame(card())
            .show(ctx, |ui| {
                let screen = ctx.content_rect();
                ui.set_width((screen.width() - 90.0).min(970.0));
                ui.set_height(screen.height() - 86.0);
                ui.horizontal(|ui| {
                    ui.add_sized(
                        vec2((ui.available_width() - 360.).max(145.), 32.),
                        egui::Label::new(strong(&data.list(self.list).unwrap().name, 20.0))
                            .truncate(),
                    );
                    self.pager(ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close |= ui.button("Close").clicked();
                    });
                });
                ui.separator();
                ScrollArea::vertical()
                    .max_height(screen.height() - 140.0)
                    .show(ui, |ui| {
                        close |= self.sheet(ui, ui.available_width() - 16.0);
                    });
            });
        close || response.should_close()
    }
}
