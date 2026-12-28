use super::selection::{Field, Group, Pick, Selection};
use crate::{
    import::{
        ParsedOrder,
        scan::{
            Area,
            guided::{self, Sheet},
        },
    },
    ui::{review::photos::page_texture, theme::*},
};
use eframe::egui::{
    self, Align, Color32, Context, CursorIcon, PointerButton, Pos2, Rect, ScrollArea, Sense,
    StrokeKind, TextureHandle, Ui, pos2, vec2,
};
use std::sync::Arc;

impl Field {
    pub fn color(self) -> Color32 {
        match self {
            Self::Product => Color32::from_rgb(33, 96, 178),
            Self::Order => TEAL,
            Self::Special => Color32::from_rgb(125, 66, 158),
        }
    }
}

pub(super) struct Canvas {
    pub sheet: Arc<Sheet>,
    pub texture: TextureHandle,
    drag: Option<Pos2>,
    pub zoom: f32,
    pub highlight: Option<usize>,
    pub center: bool,
}

impl Canvas {
    pub fn new(ctx: &Context, sheet: Sheet) -> Self {
        Self {
            texture: page_texture(ctx, &sheet.image),
            sheet: Arc::new(sheet),
            drag: None,
            zoom: 1.,
            highlight: None,
            center: false,
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        selection: &mut Selection,
        preview: Option<&ParsedOrder>,
    ) -> Result<bool, String> {
        let available = ui.available_size();
        let size = vec2(
            self.sheet.image.width() as f32,
            self.sheet.image.height() as f32,
        );
        let fit = ((available.x - 14.) / size.x).min((available.y - 14.) / size.y);
        let scale = fit * self.zoom;
        let source = egui::scroll_area::ScrollSource {
            drag: preview.is_some(),
            ..egui::scroll_area::ScrollSource::ALL
        };
        ui.painter()
            .rect_filled(ui.available_rect_before_wrap(), 6, CANVAS);
        ScrollArea::both()
            .id_salt("select columns")
            .auto_shrink([false, false])
            .scroll_source(source)
            .show(ui, |ui| {
                let page = size * scale;
                let (space, _) = ui.allocate_exact_size(available.max(page), Sense::hover());
                let rect = Rect::from_center_size(space.center(), page);
                let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
                ui.painter().image(self.texture.id(), rect, uv, WHITE);
                let screen = |a: Area| {
                    Rect::from_min_size(
                        rect.min + vec2(a.x as f32, a.y as f32) * scale,
                        vec2(a.w as f32, a.h as f32) * scale,
                    )
                };
                if let Some(order) = preview {
                    for (i, line) in order.lines.iter().enumerate() {
                        let Some(cell) = &line.scan else {
                            continue;
                        };
                        let target = screen(cell.order);
                        let color = if cell.empty {
                            MUTED
                        } else if line.quantity == 0 {
                            Color32::from_rgb(211, 118, 8)
                        } else {
                            TEAL
                        };
                        ui.painter()
                            .rect_stroke(target, 1, (1., color), StrokeKind::Inside);
                        if self.highlight == Some(i) {
                            for area in [cell.product, cell.order] {
                                ui.painter().rect_stroke(
                                    screen(area),
                                    1,
                                    (2., ERROR),
                                    StrokeKind::Outside,
                                );
                            }
                            if self.center {
                                ui.scroll_to_rect(target, Some(Align::Center));
                                self.center = false;
                            }
                        }
                    }
                    return Ok(false);
                }
                for (i, group) in selection.groups.iter().enumerate() {
                    paint_group(ui, group, i == selection.index, &self.sheet, screen);
                }

                let response = ui
                    .interact(rect, "column picker image".into(), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::Crosshair);
                let coord = |p: Pos2| ((p.clamp(rect.min, rect.max) - rect.min) / scale).to_pos2();
                if response.drag_started_by(PointerButton::Primary) {
                    self.drag = ui.input(|i| i.pointer.press_origin()).map(coord);
                }
                let end = response.drag_stopped_by(PointerButton::Primary);
                let pick = if let Some(start) = self.drag {
                    if end {
                        self.drag = None;
                    }
                    ui.input(|i| i.pointer.interact_pos()).map(|pos| {
                        if !end && self.zoom > 1. {
                            ui.scroll_to_rect(Rect::from_center_size(pos, vec2(32., 32.)), None);
                        }
                        let bounds = Rect::from_two_pos(start, coord(pos));
                        Pick::Draw(Area {
                            x: bounds.left().round() as u32,
                            y: bounds.top().round() as u32,
                            w: (bounds.right().round() - bounds.left().round()).max(1.) as u32,
                            h: (bounds.bottom().round() - bounds.top().round()).max(1.) as u32,
                        })
                    })
                } else {
                    response
                        .hover_pos()
                        .map(|p| Pick::Column(coord(p).x as u32))
                };
                let Some(pick) = pick else { return Ok(false) };
                let proposed = selection.proposed(&self.sheet, pick);
                if end || response.clicked() {
                    selection.select(proposed?);
                    return Ok(true);
                }
                if let Ok(group) = proposed
                    && let Some(field) = selection.field
                    && let Some(area) = group.area(field)
                {
                    let color = field.color();
                    ui.painter()
                        .rect_filled(screen(area), 1, color.gamma_multiply(0.16));
                    ui.painter()
                        .rect_stroke(screen(area), 1, (2., color), StrokeKind::Outside);
                }
                Ok(false)
            })
            .inner
    }
}

fn paint_group(
    ui: &Ui,
    group: &Group,
    current: bool,
    sheet: &Sheet,
    screen: impl Fn(Area) -> Rect,
) {
    let dividers = group
        .block()
        .ok()
        .filter(|b| current && guided::validate(sheet, std::slice::from_ref(b)).is_ok())
        .map(|b| guided::boundaries(sheet, &b))
        .unwrap_or_default();
    for field in [Field::Product, Field::Order, Field::Special] {
        let Some(area) = group.area(field) else {
            continue;
        };
        let rect = screen(area);
        let color = field.color();
        let width = if current { 2. } else { 1. };
        ui.painter().rect_filled(
            rect,
            0,
            color.gamma_multiply(if current { 0.14 } else { 0.07 }),
        );
        ui.painter()
            .rect_stroke(rect, 1, (width, color), StrokeKind::Inside);
        if rect.height() >= 4. * dividers.len() as f32 {
            for &y in dividers.iter().skip(1) {
                let pos = rect.top() + (y - area.y) as f32 * rect.height() / area.h as f32;
                ui.painter()
                    .hline(rect.x_range(), pos, (1., color.gamma_multiply(0.55)));
            }
        }
    }
}
