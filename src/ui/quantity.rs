use eframe::egui::{
    Id, Key, Modifiers, Response, TextEdit, Ui,
    text::{CCursor, CCursorRange},
};

/// Move between editable quantities in the visible, filtered order.
pub fn next(ui: &Ui, mut fields: impl Iterator<Item = Id>) -> Option<Id> {
    let focus = ui.memory(|m| m.focused())?;
    let mut previous = None;
    while let Some(field) = fields.next() {
        if field == focus {
            return ui.input_mut(|input| {
                if input.consume_key(Modifiers::SHIFT, Key::Enter)
                    || input.consume_key(Modifiers::NONE, Key::ArrowUp)
                {
                    Some(previous.unwrap_or(field))
                } else if input.consume_key(Modifiers::NONE, Key::Enter)
                    || input.consume_key(Modifiers::NONE, Key::ArrowDown)
                {
                    Some(fields.next().unwrap_or(field))
                } else {
                    None
                }
            });
        }
        previous = Some(field);
    }
    None
}

pub fn select(response: &Response, focus: bool, value: &str) {
    if focus {
        response.request_focus();
        response.scroll_to_me(None);
    }
    if (response.gained_focus() || focus)
        && let Some(mut state) = TextEdit::load_state(&response.ctx, response.id)
    {
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new(value.chars().count()),
        )));
        state.store(&response.ctx, response.id);
    }
}
