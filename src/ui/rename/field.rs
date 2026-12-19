use super::{Target, finish};
use crate::app::App;
use eframe::egui::{
    text::{CCursor, CCursorRange},
    *,
};

pub(super) fn show(
    app: &mut App,
    ui: &mut Ui,
    rect: Rect,
    target: Target,
    font: FontId,
    color: Color32,
) -> bool {
    if !app.rename.as_ref().is_some_and(|rename| {
        rename.target == target && rename.surface.is_none_or(|surface| surface == ui.id())
    }) || !ui.is_rect_visible(rect)
    {
        return false;
    }
    let mut rename = app.rename.take().unwrap();
    let focusing = rename.focus;
    let cancel = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    let enter = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
    let edit_id = ui.id().with(("inline-name", target));
    let response = ui.put(
        rect,
        TextEdit::singleline(&mut rename.text)
            .id(edit_id)
            .font(font)
            .text_color(color)
            .margin(vec2(3.0, 2.0))
            .desired_width(rect.width()),
    );
    if focusing {
        response.request_focus();
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), edit_id) {
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(rename.text.chars().count()),
            )));
            state.store(ui.ctx(), edit_id);
        }
        rename.focus = false;
        ui.ctx().request_repaint();
    }
    rename.shown_frame = Some(ui.ctx().cumulative_frame_nr());
    if cancel {
        response.surrender_focus();
        ui.ctx().request_repaint();
    } else if enter || (!focusing && response.lost_focus()) {
        response.surrender_focus();
        finish(app, rename);
        ui.ctx().request_repaint();
    } else {
        app.rename = Some(rename);
    }
    true
}
