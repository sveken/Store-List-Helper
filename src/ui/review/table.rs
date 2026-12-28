use super::{Filter, ReviewUi, Viewer, photos::Photos};
use crate::import::{Choice, Draft, Issue, Match, Review, Scope};
use crate::model::Product;
use crate::ui::theme::*;
use eframe::egui::{
    self, Align, Align2, Button, Layout, Rect, ScrollArea, TextEdit, Ui, UiBuilder, pos2, vec2,
};

fn quantity_id(file: usize, row: usize) -> egui::Id {
    egui::Id::new(("review quantity", file, row))
}

#[cfg(test)]
mod tests;

impl ReviewUi {
    pub(super) fn table(
        &mut self,
        ui: &mut Ui,
        draft: &mut Draft,
        review: &Review,
        products: &[Product],
    ) -> (Option<usize>, bool) {
        let selected = self.index;
        let mut changed = false;
        let mut pick = None;
        let scanned = draft.rows.iter().any(|r| r.source.scan.is_some());
        let mut table = Table::heading(ui, selected, scanned);
        let query = self.search.trim().to_lowercase();
        let rows: Vec<_> = draft
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let product = review.matches[i]
                    .product()
                    .or(review.suggestions[i])
                    .and_then(|id| products.iter().find(|p| p.id == id));
                // Finish typing a corrected quantity before it disappears from the filter.
                let focused = ui.memory(|m| m.has_focus(quantity_id(selected, i)));
                if self.filter == Filter::Issues && review.issues[i].is_none() && !focused
                    || self.filter == Filter::Special
                        && (!review.on_special[i] || row.choice == Choice::Skip)
                    || self.filter == Filter::All
                        && row.source.blank()
                        && row.choice == Choice::Skip
                    || self.filter == Filter::Blanks && !row.source.blank()
                {
                    return None;
                }
                if !query.is_empty()
                    && !row.source.name.to_lowercase().contains(&query)
                    && !row.source.code.to_lowercase().contains(&query)
                    && !product.is_some_and(|p| p.name.to_lowercase().contains(&query))
                {
                    return None;
                }
                Some((i, product))
            })
            .collect();
        table.focus = crate::ui::quantity::next(
            ui,
            rows.iter()
                .filter(|(i, _)| draft.rows[*i].choice != Choice::Skip)
                .map(|(i, _)| quantity_id(selected, *i)),
        );
        // Navigation, separator and two lines of totals beside the final actions.
        let footer = 104.0
            + if self.footer_error().is_some() {
                32.0
            } else {
                0.0
            };
        ScrollArea::vertical()
            .id_salt(("scan", selected, self.filter as u8, &query))
            .auto_shrink([false, false])
            .max_height((ui.available_height() - footer).max(55.0))
            .show(ui, |ui| {
                if rows.is_empty() {
                    ui.add_space(12.0);
                    ui.label(if draft.rows.is_empty() && draft.manual_pages().next().is_some() {
                        "The scan is saved. Quantities you enter beside the page will appear here."
                    } else if self.filter == Filter::Issues && review.todo() == 0 {
                        "All issues resolved. Check the quantities before applying."
                    } else {
                        "No items match this filter."
                    });
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, product) in rows {
                    ui.push_id((selected, i), |ui| {
                        if self.jump == Some(i) {
                            ui.scroll_to_cursor(Some(Align::Center));
                            self.jump = None;
                        }
                        let top = ui.cursor().min;
                        let result = table.row(ui, draft, review, i, product, &mut self.photos);
                        if self.highlight == Some(i) {
                            let rect = Rect::from_min_max(
                                top,
                                pos2(ui.max_rect().right(), ui.cursor().min.y),
                            );
                            ui.painter()
                                .rect_stroke(rect, 3, (2., TEAL), egui::StrokeKind::Inside);
                        }
                        if result.changed {
                            self.highlight = None;
                            draft.line_edited(i);
                        }
                        if let Some(page) = result.page {
                            let focus = (!draft.pages[page].guided
                                || draft.rows[i].source.scan.is_some())
                            .then_some(i);
                            self.open_page = Some(Viewer::new(page, focus));
                        }
                        if result.pick {
                            pick = Some(i);
                        }
                        changed |= result.changed;
                    });
                }
            });

        (pick, changed)
    }
}

struct Table {
    file: usize,
    focus: Option<egui::Id>,
    source: f32,
    product: f32,
    status: f32,
    quantity: f32,
    special: f32,
    skip: f32,
}

#[derive(Default)]
struct RowAction {
    pick: bool,
    changed: bool,
    page: Option<usize>,
}

impl Table {
    fn heading(ui: &mut Ui, file: usize, scanned: bool) -> Self {
        let (area, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 31.0), egui::Sense::hover());
        let status = area.right() - 356.0;
        let table = Self {
            file,
            focus: None,
            source: area.left() + 9.0,
            product: area.left() + (status - area.left()) * 0.5,
            status,
            quantity: area.right() - 228.0,
            special: area.right() - 132.0,
            skip: area.right() - 56.0,
        };
        ui.painter().rect_filled(area, 4, CANVAS);
        for (text, x) in [
            (
                if scanned {
                    "Scan   ·   Item and Order"
                } else {
                    "Source item"
                },
                table.source,
            ),
            ("Catalogue product", table.product),
            ("Match", table.status),
            ("Order", table.quantity - 18.),
            ("On special", table.special - 29.),
            ("Skip", table.skip - 12.),
        ] {
            ui.painter().text(
                pos2(x, area.center().y),
                Align2::LEFT_CENTER,
                text,
                semibold(13.0),
                MUTED,
            );
        }
        table
    }

    fn row(
        &self,
        ui: &mut Ui,
        draft: &mut Draft,
        review: &Review,
        i: usize,
        product: Option<&Product>,
        photos: &mut Photos,
    ) -> RowAction {
        let mut result = RowAction::default();
        let height = if draft.rows[i].source.scan.is_some() {
            64.0
        } else {
            52.0
        };
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        let id = quantity_id(self.file, i);
        if !ui.is_rect_visible(rect) && self.focus != Some(id) && !ui.memory(|m| m.has_focus(id)) {
            return result;
        }
        let y = rect.center().y;
        let scope = draft.scope(&draft.rows[i]);
        let row = &mut draft.rows[i];
        let mut skip = row.choice == Choice::Skip;
        let issue = review.issues[i];
        if issue.is_some() {
            ui.painter()
                .rect_filled(rect, 0, egui::Color32::from_rgb(255, 248, 236));
        }
        ui.painter()
            .hline(rect.x_range(), rect.bottom() - 0.5, (1.0, CANVAS));
        let cell = |x: f32, width: f32| Rect::from_center_size(pos2(x, y), vec2(width, 32.0));
        let source_rect = Rect::from_min_max(
            pos2(self.source, rect.top() + 4.0),
            pos2(self.product - 10., rect.bottom()),
        );
        let mut source = ui.new_child(
            UiBuilder::new()
                .max_rect(source_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        source.spacing_mut().interact_size.y = 19.0;
        let mut details = Vec::new();
        if let Some(scan) = &row.source.scan {
            let image_rect = Rect::from_min_size(source_rect.min, vec2(source_rect.width(), 34.));
            if photos.strip(
                &mut source,
                &draft.pages,
                scan,
                image_rect,
                Some(&row.source.location),
            ) {
                result.page = Some(scan.page);
            }
            details.push(if row.source.name.is_empty() {
                "Unreadable name".into()
            } else {
                row.source.name.clone()
            });
        } else if let Some(page) = row.source.manual_page {
            if source
                .link(format!("Page {}   ·   Manual entry", page + 1))
                .clicked()
            {
                result.page = Some(page);
            }
            details.push(row.source.name.clone());
        } else {
            source
                .add(egui::Label::new(strong(&row.source.name, 14.0)).truncate())
                .on_hover_text(&row.source.name);
            details.push(format!("{} ordered", row.source.quantity));
            if !row.source.location.is_empty() {
                details.push(row.source.location.clone());
            }
        }
        if row.source.special {
            details.push("special".into());
        }
        if !row.source.code.is_empty() {
            details.push(row.source.code.clone());
        }
        if !row.source.size.is_empty() {
            details.push(row.source.size.clone());
        }
        let details = details.join("  ·  ");
        source.spacing_mut().item_spacing.y = 0.;
        source
            .add(egui::Label::new(caption(&details)).truncate())
            .on_hover_text(super::source_hint(&details, &row.source.retry_name));
        let suggestion = product.filter(|_| review.suggestions[i].is_some());
        let name = product.map(|p| p.name.as_str()).unwrap_or(if skip {
            "Skipped"
        } else {
            "Choose product…"
        });
        let pick_rect = Rect::from_min_max(
            pos2(self.product, y - 16.0),
            pos2(self.status - 14.0, y + 16.0),
        );
        result.pick = ui
            .place(
                pick_rect,
                Button::new(strong(name, 14.0).color(
                    if product.is_none() || suggestion.is_some() {
                        TEAL
                    } else {
                        INK
                    },
                ))
                .truncate(),
            )
            .on_hover_text(if suggestion.is_some() {
                format!("{name}\nClick to review or change the suggestion")
            } else {
                format!("{name}  ·  Change product")
            })
            .clicked();
        let (label, color) = match (issue, review.matches[i]) {
            (Some(Issue::Quantity), _) if row.quantity.is_empty() => ("Enter qty", ERROR),
            (Some(Issue::Quantity), _) => ("Use 1–9999", ERROR),
            (Some(Issue::Duplicate), _) => ("Duplicate", ERROR),
            (Some(Issue::Mapping), _) => ("Rule conflict", ERROR),
            (Some(Issue::Special), _) => ("", ERROR),
            (_, Match::Exact(_)) => ("Exact", TEAL),
            (_, Match::Saved(_)) => ("Saved", TEAL),
            (_, Match::Chosen(_)) if row.source.manual_page.is_some() => ("Manual", TEAL),
            (_, Match::Chosen(_)) => (
                match scope {
                    Scope::Once => "Once",
                    Scope::Store => "This store",
                    Scope::All => "All stores",
                },
                TEAL,
            ),
            (_, Match::Missing) if suggestion.is_some() => ("Suggested", TEAL),
            (_, Match::Missing) => ("Review", ERROR),
            (_, Match::Skipped) => ("Skipped", MUTED),
        };
        ui.painter().text(
            pos2(self.status, if suggestion.is_some() { y - 13. } else { y }),
            Align2::LEFT_CENTER,
            label,
            semibold(13.0),
            color,
        );
        if let Some(product) = suggestion {
            let button_rect =
                Rect::from_center_size(pos2(self.status + 42., y + 10.), vec2(84., 30.));
            if ui
                .place(
                    button_rect,
                    Button::new(strong("Use once", 13.0).color(TEAL)).fill(TINT),
                )
                .on_hover_text(format!("Use {} for this line only", product.name))
                .clicked()
            {
                row.choice = Choice::Product(product.id);
                row.scope = Some(Scope::Once);
                result.changed = true;
            }
        }
        if issue == Some(Issue::Special)
            && ui
                .place(cell(self.status + 36., 101.), Button::new("Verify flag"))
                .on_hover_text(
                    "Check the unclear mark against the source, then confirm the displayed tick.",
                )
                .clicked()
        {
            row.verify_special(review.on_special[i]);
            result.changed = true;
        }
        if !skip {
            let response = ui
                .place(
                    cell(self.quantity, 69.0),
                    TextEdit::singleline(&mut row.quantity)
                        .id(id)
                        .char_limit(32)
                        .hint_text("?")
                        .horizontal_align(Align::Center)
                        .vertical_align(Align::Center)
                        .font(semibold(15.0)),
                )
                .on_hover_text("Enter moves down   ·   Shift + Enter moves up");
            crate::ui::quantity::select(&response, self.focus == Some(id), &row.quantity);
            result.changed |= response.changed();
            let mut special = review.on_special[i];
            if ui
                .place(
                    cell(self.special, 26.0),
                    egui::Checkbox::without_text(&mut special),
                )
                .on_hover_text(if special && !row.special {
                    "Shared by another store. Untick to clear this special for the group when you apply."
                } else {
                    "Applying this flag also updates any stores in the same specials group."
                })
                .changed()
            {
                row.set_special(special);
                result.changed = true;
            }
        }
        if ui
            .place(
                cell(self.skip, 26.0),
                egui::Checkbox::without_text(&mut skip),
            )
            .on_hover_text("Exclude this line from the order")
            .changed()
        {
            row.choice = if skip { Choice::Skip } else { Choice::Auto };
            row.scope = None;
            result.changed = true;
        }
        result
    }
}
