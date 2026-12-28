use super::canvas::Canvas;
use crate::{
    import::ParsedOrder,
    ui::{review::photos::paint_strip, theme::*},
};
use eframe::egui::{
    Align2, CursorIcon, Label, Rect, ScrollArea, Sense, StrokeKind, Ui, pos2, vec2,
};

pub(super) fn show(
    ui: &mut Ui,
    canvas: &mut Canvas,
    order: &ParsedOrder,
    manual: usize,
) -> (bool, bool) {
    let marked = order.lines.iter().filter(|line| !line.blank()).count();
    let uncertain = order
        .lines
        .iter()
        .filter(|l| !l.blank() && l.quantity == 0)
        .count();
    ui.label(strong(
        format!("{marked} marked   ·   {uncertain} unclear"),
        16.,
    ));
    ui.label(caption(
        "Only selected groups are included. Check for missed rows and specials.",
    ));
    if manual > 0 {
        ui.colored_label(AMBER, "Your manual entries stay. Check for duplicates.");
    }
    ScrollArea::vertical()
        .id_salt("new scan rows")
        .max_height((ui.available_height() - 50.).max(60.))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            for (i, line) in order.lines.iter().enumerate() {
                let Some(cell) = line.scan.as_ref().filter(|cell| !cell.empty) else {
                    continue;
                };
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width() - 8., 58.), Sense::click());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let name = if line.name.is_empty() {
                    "Unreadable name"
                } else {
                    &line.name
                };
                let response = response
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_ui(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(470., 56.), Sense::hover());
                        paint_strip(ui, &canvas.texture, &order.pages[0], cell, rect);
                        ui.label(caption(name));
                        ui.label(caption("Click to locate this row on the page."));
                    });
                if response.clicked() {
                    canvas.highlight = Some(i);
                    canvas.center = true;
                }
                let selected = canvas.highlight == Some(i);
                let ink = if selected || response.hovered() {
                    TEAL
                } else {
                    LINE
                };
                ui.painter()
                    .rect_filled(rect, 5, if selected { TINT } else { WHITE });
                ui.painter()
                    .rect_stroke(rect, 5, (1., ink), StrokeKind::Inside);
                let (quantity, color) = if line.quantity == 0 {
                    ("?".to_owned(), AMBER)
                } else {
                    (line.quantity.to_string(), TEAL)
                };
                ui.painter().text(
                    pos2(rect.left() + 25., rect.center().y),
                    Align2::CENTER_CENTER,
                    quantity,
                    semibold(17.),
                    color,
                );
                let strip = Rect::from_min_max(rect.min + vec2(50., 5.), rect.max - vec2(6., 24.));
                paint_strip(ui, &canvas.texture, &order.pages[0], cell, strip);
                let label = Rect::from_min_max(strip.left_bottom(), rect.max - vec2(6., 3.));
                let prefix = if cell.check_special {
                    "Check special · "
                } else if line.special {
                    "Special · "
                } else {
                    ""
                };
                ui.place(
                    label,
                    Label::new(caption(format!("{prefix}{name}")))
                        .truncate()
                        .selectable(false),
                );
            }
        });
    ui.horizontal(|ui| {
        let change = ui.button("Adjust columns").clicked();
        let accept = ui.add(primary("Use scan")).clicked();
        (change, accept)
    })
    .inner
}
