use super::{Filter, ReviewUi};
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
                let mut pixels = page.decode()?;
                let side = ctx.input(|i| i.max_texture_side) as u32;
                if pixels.width().max(pixels.height()) > side {
                    let scale = side as f32 / pixels.width().max(pixels.height()) as f32;
                    pixels = image::imageops::thumbnail(
                        &pixels,
                        (pixels.width() as f32 * scale).max(1.) as u32,
                        (pixels.height() as f32 * scale).max(1.) as u32,
                    );
                }
                let size = [pixels.width() as usize, pixels.height() as usize];
                Ok(ctx.load_texture(
                    format!("source {index}"),
                    ColorImage::from_gray(size, pixels.as_raw()),
                    TextureOptions::LINEAR,
                ))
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
        let draw = |ui: &Ui, rect: Rect| {
            let mut fields = vec![source.product];
            if let Some(mark) = source.special {
                fields.push(mark);
            }
            fields.push(source.order);
            let width = fields.iter().map(|a| a.w).sum::<u32>() as f32;
            let height = fields.iter().map(|a| a.h).max().unwrap() as f32;
            let scale = ((rect.width() - 8.) / width).min(rect.height() / height);
            let mut left = rect.left();
            for area in fields {
                let size = vec2(area.w as f32, area.h as f32) * scale;
                let target = Rect::from_min_size(pos2(left, rect.center().y - size.y / 2.), size);
                ui.painter()
                    .image(texture.id(), target, uv(page, area), WHITE);
                left = target.right() + 4.;
            }
        };
        draw(ui, rect);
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
                draw(ui, rect);
                ui.label(caption("Click to see the full page"));
            })
            .clicked()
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
}

impl Viewer {
    pub fn new(page: usize, focus: Option<usize>) -> Self {
        Self {
            page,
            focus,
            zoom: if focus.is_some() { 1.8 } else { 1.0 },
            centered: false,
        }
    }

    pub fn show(&mut self, ctx: &Context, draft: &Draft, review: &mut ReviewUi) -> bool {
        let mut close = false;
        let mut jump = None;
        let id = "source pages".into();
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(ctx.content_rect().height() - 56.))
            .frame(card())
            .show(ctx, |ui| {
                let width = (ctx.content_rect().width() - 110.).clamp(560., 1500.);
                ui.set_width(width);
                ui.set_height((ctx.content_rect().height() - 86.).max(280.));
                ui.horizontal(|ui| {
                    ui.heading("Source");
                    let pages = draft.pages.len();
                    if ui
                        .add_enabled(self.page > 0, egui::Button::new("Previous"))
                        .clicked()
                    {
                        self.page -= 1;
                        self.focus = None;
                    }
                    ui.label(format!("{} / {pages}", self.page + 1));
                    if ui
                        .add_enabled(self.page + 1 < pages, egui::Button::new("Next"))
                        .clicked()
                    {
                        self.page += 1;
                        self.focus = None;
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
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.button("Close").clicked()
                    });
                });
                if draft.rows.iter().any(|r| r.source.scan.is_some()) {
                    ui.label(caption(
                        "Click any outlined Order cell to review it. Grey cells are skipped.",
                    ));
                }
                let texture = match review.photos.texture(ctx, &draft.pages, self.page) {
                    Ok(texture) => texture,
                    Err(e) => {
                        ui.colored_label(ERROR, e);
                        return;
                    }
                };
                let page = &draft.pages[self.page];
                ScrollArea::both()
                    .id_salt(("source", review.index, self.page))
                    .max_height(ui.available_height())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let scale = (width - 18.) * self.zoom / page.width as f32;
                        let size = vec2(page.width as f32, page.height as f32) * scale;
                        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                        ui.painter().image(
                            texture.id(),
                            rect,
                            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                            WHITE,
                        );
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
            });
        if let Some(index) = jump {
            let row = &draft.rows[index];
            review.filter = if row.source.blank() && row.choice == Choice::Skip {
                Filter::Blanks
            } else {
                Filter::All
            };
            review.search.clear();
            review.jump = Some(index);
            review.highlight = Some(index);
            return true;
        }
        close || modal.should_close()
    }
}
