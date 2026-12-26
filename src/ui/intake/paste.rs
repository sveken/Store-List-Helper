use super::{App, Batch, Dialog, Step};
use crate::import::{self, ParsedOrder};
use crate::ui::theme::*;
use eframe::egui::{self, Align, Context, Event, Layout, ScrollArea, TextEdit};

#[cfg(test)]
mod tests;

pub(in crate::ui) struct PasteOrder {
    text: String,
    parsed: Option<Result<ParsedOrder, String>>,
    focus: bool,
}

impl PasteOrder {
    fn parse(&mut self) {
        self.parsed = (!self.text.trim().is_empty()).then(|| import::paste(&self.text));
        if self.text.len() > import::TEXT_LIMIT {
            self.text.clear();
        }
    }
}

impl App {
    pub(super) fn open_paste(&mut self, text: String) {
        let mut paste = PasteOrder {
            text,
            parsed: None,
            focus: true,
        };
        paste.parse();
        self.dialog = Some(Dialog::Paste(paste));
    }

    pub(in crate::ui) fn receive_paste(&mut self, ctx: &Context) {
        if self.step != Step::Import
            || self.dialog.is_some()
            || self.save_error.is_some()
            || self.inbox.busy()
        {
            return;
        }
        // Consume the explicit paste, so the newly focused editor won't insert it twice.
        let text = ctx.input_mut(|input| {
            let i = input
                .events
                .iter()
                .position(|e| matches!(e, Event::Paste(_)))?;
            Some(input.events.remove(i))
        });
        if let Some(Event::Paste(text)) = text {
            self.open_paste(text);
        }
    }

    pub(in crate::ui) fn paste_dialog(&mut self, ctx: &Context, paste: &mut PasteOrder) -> bool {
        let mut add = false;
        let mut cancel = false;
        let modal = egui::Modal::new("paste".into())
            .frame(card())
            .show(ctx, |ui| {
                ui.set_width(540.0);
                ui.heading("Paste an email order");
                ui.label(caption(
                    "One item per line, e.g. 3 x Small rolls (A12, box) or 2 x Baguette",
                ));
                ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    let field = ui.add(
                        TextEdit::multiline(&mut paste.text)
                            .hint_text("Paste the email body here")
                            .desired_rows(9)
                            .desired_width(f32::INFINITY),
                    );
                    if std::mem::take(&mut paste.focus) {
                        field.request_focus();
                    }
                    if field.changed() {
                        paste.parse();
                    }
                });
                match &paste.parsed {
                    Some(Ok(order)) => {
                        let lines = line_count(order.lines.len());
                        let packs =
                            pack_count(order.lines.iter().map(|l| u64::from(l.quantity)).sum());
                        ui.label(strong(format!("{lines}   ·   {packs}"), 16.).color(TEAL));
                        for warning in &order.warnings {
                            ui.colored_label(ERROR, warning);
                        }
                    }
                    Some(Err(reason)) => {
                        ui.colored_label(ERROR, reason);
                    }
                    None => {
                        ui.label(caption(
                            "Check the line and pack counts before adding the order.",
                        ));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    add = ui
                        .add_enabled(matches!(paste.parsed, Some(Ok(_))), primary("Add order"))
                        .clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if add && let Some(Ok(order)) = paste.parsed.take() {
            self.accept(
                ctx,
                Batch {
                    orders: vec![("Pasted email".into(), order)],
                    ..Batch::default()
                },
            );
            return true;
        }
        cancel || modal.should_close()
    }
}
