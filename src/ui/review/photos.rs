use super::{Filter, ReviewUi, columns};
use crate::{
    import::{
        Choice, Draft,
        scan::{Area, Page, Source},
    },
    ui::theme::*,
};
use eframe::egui::{
    self, Align, ColorImage, Context, Layout, Rect, ScrollArea, Sense, StrokeKind, TextureHandle,
    TextureOptions, Ui, pos2, vec2,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Photos {
    textures: BTreeMap<usize, Result<TextureHandle, String>>,
}

pub(super) fn page_texture(ctx: &Context, pixels: &image::GrayImage) -> TextureHandle {
    let side = ctx.input(|i| i.max_texture_side) as u32;
    let thumbnail;
    let pixels = if pixels.width().max(pixels.height()) > side {
        let scale = side as f32 / pixels.width().max(pixels.height()) as f32;
        thumbnail = image::imageops::thumbnail(
            pixels,
            (pixels.width() as f32 * scale).max(1.) as u32,
            (pixels.height() as f32 * scale).max(1.) as u32,
        );
        &thumbnail
    } else {
        pixels
    };
    let size = [pixels.width() as usize, pixels.height() as usize];
    ctx.load_texture(
        "source page",
        ColorImage::from_gray(size, pixels.as_raw()),
        TextureOptions::LINEAR,
    )
}

impl Photos {
    fn texture(
        &mut self,
        ctx: &Context,
        pages: &[Page],
        index: usize,
    ) -> Result<&TextureHandle, &str> {
        // A page may use 28 MB of GPU memory. Keep only neighbouring pages.
        if !self.textures.contains_key(&index) {
            self.textures.retain(|&i, _| i.abs_diff(index) <= 1);
        }
        self.textures
            .entry(index)
            .or_insert_with(|| {
                let page = pages.get(index).ok_or("Missing source page.")?;
                Ok(page_texture(ctx, &page.decode()?))
            })
            .as_ref()
            .map_err(String::as_str)
    }

    pub fn error(&self) -> Option<&str> {
        self.textures
            .values()
            .find_map(|r| r.as_ref().err().map(String::as_str))
    }

    pub fn strip(
        &mut self,
        ui: &mut Ui,
        pages: &[Page],
        source: &Source,
        rect: Rect,
        description: Option<&str>,
    ) -> bool {
        if !ui.is_rect_visible(rect) {
            return false;
        }
        let Ok(texture) = self.texture(ui.ctx(), pages, source.page) else {
            return false;
        };
        let page = &pages[source.page];
        paint_strip(ui, texture, page, source, rect);
        let Some(description) = description else {
            ui.advance_cursor_after_rect(rect);
            return false;
        };
        let response = ui
            .allocate_rect(rect, Sense::click())
            .on_hover_cursor(egui::CursorIcon::ZoomIn);
        response
            .on_hover_ui(|ui| {
                ui.label(caption(description));
                let (rect, _) = ui.allocate_exact_size(vec2(495., 56.), Sense::hover());
                paint_strip(ui, texture, page, source, rect);
                ui.label(caption("Click to see the full page"));
            })
            .clicked()
    }
}

pub(super) fn paint_strip(
    ui: &Ui,
    texture: &TextureHandle,
    page: &Page,
    source: &Source,
    rect: Rect,
) {
    let fields = [Some(source.product), source.special, Some(source.order)];
    let width = fields.iter().flatten().map(|a| a.w).sum::<u32>() as f32;
    let height = fields.iter().flatten().map(|a| a.h).max().unwrap() as f32;
    let scale = ((rect.width() - 8.) / width).min(rect.height() / height);
    let mut left = rect.left();
    for area in fields.into_iter().flatten() {
        let size = vec2(area.w as f32, area.h as f32) * scale;
        let target = Rect::from_min_size(pos2(left, rect.center().y - size.y / 2.), size);
        ui.painter()
            .image(texture.id(), target, uv(page, area), WHITE);
        left = target.right() + 4.;
    }
}

fn uv(page: &Page, a: Area) -> Rect {
    let point = |x: u32, y: u32| pos2(x as f32 / page.width as f32, y as f32 / page.height as f32);
    Rect::from_min_max(point(a.x, a.y), point(a.x + a.w, a.y + a.h))
}

pub(in crate::ui) struct Viewer {
    page: usize,
    focus: Option<usize>,
    zoom: f32,
    centered: bool,
    turns: u8,
    entry: super::manual::ManualEntry,
    columns: Option<Box<columns::Picker>>,
}

impl Viewer {
    pub fn new(page: usize, focus: Option<usize>) -> Self {
        Self {
            page,
            focus,
            zoom: if focus.is_some() { 1.8 } else { 1.0 },
            centered: false,
            turns: 0,
            entry: Default::default(),
            columns: None,
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, draft: &Draft) -> bool {
        ui.horizontal(|ui| {
            ui.heading("Source");
            let pages = draft.pages.len();
            if ui
                .add_enabled(self.page > 0, egui::Button::new("Previous"))
                .clicked()
            {
                *self = Self::new(self.page - 1, None);
            }
            ui.label(format!("{} / {pages}", self.page + 1));
            if ui
                .add_enabled(self.page + 1 < pages, egui::Button::new("Next"))
                .clicked()
            {
                *self = Self::new(self.page + 1, None);
            }
            if ui.button("−").on_hover_text("Zoom out").clicked() {
                self.zoom = (self.zoom - 0.25).max(0.5);
                self.centered = false;
            }
            ui.label(format!("{:.0}%", self.zoom * 100.));
            if ui.button("+").on_hover_text("Zoom in").clicked() {
                self.zoom = (self.zoom + 0.25).min(4.0);
                self.centered = false;
            }
            if ui.button("Fit width").clicked() {
                self.zoom = 1.;
                self.centered = false;
            }
            if draft.is_manual_page(self.page) {
                if ui
                    .button("Rotate")
                    .on_hover_text("Turn this view clockwise")
                    .clicked()
                {
                    self.turns = (self.turns + 1) % 4;
                }
                if ui.add(primary("Select columns")).clicked() {
                    self.columns = Some(Box::new(columns::Picker::new(
                        self.page,
                        self.turns,
                        &draft.pages[self.page],
                    )));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.button("Close").clicked()
            })
            .inner
        })
        .inner
    }

    pub fn show(
        &mut self,
        ctx: &Context,
        data: &mut crate::model::Workspace,
        review: &mut ReviewUi,
    ) -> (bool, bool) {
        let mut close = false;
        let mut jump = None;
        let mut changed = false;
        let file = review.selected();
        let id = "source pages".into();
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(ctx.content_rect().height() - 56.))
            .frame(card())
            .show(ctx, |ui| {
                let width = (ctx.content_rect().width() - 110.).clamp(560., 1500.);
                ui.set_width(width);
                ui.set_height((ctx.content_rect().height() - 86.).max(280.));
                if let Some(picker) = &mut self.columns {
                    let imports = &mut data.imports;
                    match picker.show(ui, &imports.pending[file], &data.products) {
                        columns::Action::Stay => {}
                        columns::Action::Back(turns) => {
                            self.turns = turns;
                            self.columns = None;
                        }
                        columns::Action::Use(order) => {
                            match imports.accept_rescan(file, self.page, order) {
                                Err(reason) => picker.error = Some(reason),
                                Ok(()) => {
                                    // The saved image, row indices and matches have changed.
                                    review.select(file);
                                    jump = imports.pending[file].rows.iter().position(|r| {
                                        !r.source.blank()
                                            && r.source
                                                .scan
                                                .as_ref()
                                                .is_some_and(|s| s.page == self.page)
                                    });
                                    close = true;
                                    changed = true;
                                }
                            }
                        }
                    }
                    return;
                }
                let draft = &data.imports.pending[file];
                close = self.toolbar(ui, draft);
                let texture = match review.photos.texture(ctx, &draft.pages, self.page) {
                    Ok(texture) => texture,
                    Err(e) => {
                        ui.colored_label(ERROR, e);
                        return;
                    }
                };
                if let Some(reason) = &draft.pages[self.page].manual_reason {
                    ui.add(egui::Label::new(caption(reason).color(AMBER)).truncate())
                        .on_hover_text(reason);
                    let sidebar = (width * 0.36).clamp(310., 440.);
                    let image = vec2(
                        width - sidebar - ui.spacing().item_spacing.x,
                        ui.available_height(),
                    );
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(image, Layout::top_down(Align::Min), |ui| {
                            ui.set_min_size(image);
                            self.page_image(ui, texture, &data.imports.pending[file], review.index)
                        });
                        ui.allocate_ui_with_layout(
                            vec2(sidebar, image.y),
                            Layout::top_down(Align::Min),
                            |ui| {
                                let edit = self.entry.show(
                                    ui,
                                    review.index,
                                    self.page,
                                    data,
                                    self.focus.take(),
                                );
                                changed = edit.changed;
                                if edit.finished {
                                    if let Some(next) =
                                        data.imports.pending[file].pending_manual_pages().next()
                                    {
                                        *self = Self::new(next, None);
                                    } else {
                                        close = true;
                                    }
                                }
                            },
                        );
                    });
                } else {
                    if draft.rows.iter().any(|r| r.source.scan.is_some()) {
                        ui.label(caption(
                            "Click any outlined Order cell to review it. Grey cells are skipped.",
                        ));
                    }
                    jump = self.page_image(ui, texture, draft, review.index);
                }
            });
        if changed {
            review.filter = Filter::All;
            review.search.clear();
            review.jump = None;
            review.highlight = None;
        }
        if let Some(index) = jump {
            let row = &data.imports.pending[file].rows[index];
            review.filter = if row.source.blank() && row.choice == Choice::Skip {
                Filter::Blanks
            } else {
                Filter::All
            };
            review.search.clear();
            review.jump = Some(index);
            review.highlight = Some(index);
            close = true;
        }
        (close || modal.should_close(), changed)
    }

    fn page_image(
        &mut self,
        ui: &mut Ui,
        texture: &TextureHandle,
        draft: &Draft,
        file: usize,
    ) -> Option<usize> {
        let page = &draft.pages[self.page];
        let width = ui.available_width();
        let mut jump = None;
        ScrollArea::both()
            .id_salt(("source", file, self.page, self.turns))
            .max_height(ui.available_height())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let size = vec2(page.width as f32, page.height as f32);
                let bounds = if self.turns % 2 == 1 {
                    vec2(size.y, size.x)
                } else {
                    size
                };
                let scale = (width - 18.) * self.zoom / bounds.x;
                let (rect, response) = ui.allocate_exact_size(bounds * scale, Sense::click());
                let image = Rect::from_center_size(rect.center(), size * scale);
                let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
                let mut mesh = egui::Mesh::with_texture(texture.id());
                mesh.add_rect_with_uv(image, uv, WHITE);
                mesh.rotate(
                    egui::emath::Rot2::from_angle(
                        f32::from(self.turns) * std::f32::consts::FRAC_PI_2,
                    ),
                    rect.center(),
                );
                ui.painter().add(mesh);
                if page.manual_reason.is_some() {
                    return;
                }
                let click = response
                    .interact_pointer_pos()
                    .filter(|_| response.clicked());
                for (index, row) in draft.rows.iter().enumerate() {
                    let Some(source) = &row.source.scan else {
                        continue;
                    };
                    if source.page != self.page {
                        continue;
                    }
                    let a = source.order;
                    let cell = Rect::from_min_size(
                        rect.min + vec2(a.x as f32, a.y as f32) * scale,
                        vec2(a.w as f32, a.h as f32) * scale,
                    );
                    let focus = self.focus == Some(index);
                    let color = if focus {
                        ERROR
                    } else if row.choice == Choice::Skip {
                        MUTED
                    } else {
                        TEAL
                    };
                    ui.painter().rect_stroke(
                        cell,
                        1,
                        (if focus { 3. } else { 1. }, color),
                        StrokeKind::Inside,
                    );
                    if focus && !self.centered {
                        ui.scroll_to_rect(cell, Some(Align::Center));
                        self.centered = true;
                    }
                    if click.is_some_and(|p| cell.contains(p)) {
                        jump = Some(index);
                    }
                }
            });
        jump
    }
}
