use crate::{
    app::App,
    ui::{prompt, theme::*},
};
use eframe::egui::{
    text::{CCursor, CCursorRange},
    *,
};

#[derive(Clone)]
pub struct SeekMeasure {
    text: String,
    focus: bool,
}

/// Opens the Seek to Measure modal pre-filled with the current 1-based measure number.
pub fn open(app: &mut App) {
    crate::ui::tempo_input::finish(app);
    app.commit_lyric();
    app.editor.finish();
    let (bar_index, _) = app.editor.project.time.bar_at(app.editor.transport.position);
    app.seek_measure = Some(SeekMeasure {
        text: (bar_index + 1).max(1).to_string(),
        focus: true,
    });
}

/// Renders and processes the Seek to Measure modal dialog if open.
pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut dialog) = app.seek_measure.take() else {
        return;
    };
    const WIDTH: f32 = 340.0;
    let mut submit = false;
    let mut cancel = false;
    let parsed = dialog.text.trim().parse::<i32>();
    let valid = parsed.as_ref().is_ok_and(|&m| (1..=9999).contains(&m));

    let modal = Modal::new(Id::new("seek-to-measure-dialog"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .stroke(Stroke::new(1.0, crate::ui::theme::DIALOG_BORDER()))
                .corner_radius(4)
                .inner_margin(24),
        )
        .backdrop_color(Color32::from_black_alpha(30))
        .show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(RichText::new(crate::i18n::t("Seek to Measure")).font(section_title_font()));
            ui.label(RichText::new(crate::i18n::t("Destination (measure number)")).color(MUTED()));

            let input_id = Id::new("seek-measure-number-input");
            if dialog.focus {
                TextEdit::store_state(ctx, input_id, Default::default());
            }
            let input = ui.add_sized(
                vec2(WIDTH, 28.0),
                TextEdit::singleline(&mut dialog.text)
                    .id(input_id)
                    .margin(vec2(6.0, 0.0))
                    .horizontal_align(Align::Center)
                    .vertical_align(Align::Center),
            );
            if dialog.focus {
                input.request_focus();
                if let Some(mut state) = TextEdit::load_state(ctx, input.id) {
                    state.cursor.set_char_range(Some(CCursorRange::two(
                        CCursor::new(0),
                        CCursor::new(dialog.text.chars().count()),
                    )));
                    state.store(ctx, input.id);
                }
                dialog.focus = false;
                ctx.request_repaint();
            }

            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let size = vec2(96.0, 32.0);
                let accent = accent(ui);
                let confirm = Button::new(RichText::new(crate::i18n::t("OK")).color(CANVAS()));
                submit |= prompt::action_button(ui, confirm, size, valid, accent).clicked();
                cancel |= ui
                    .add_sized(size, Button::new(crate::i18n::t("CANCEL")))
                    .clicked();
            });
        });

    if modal.is_top_modal && !modal.any_popup_open {
        cancel |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if valid {
            submit |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        }
    }

    let input_id = Id::new("seek-measure-number-input");
    if cancel {
        ctx.memory_mut(|m| m.surrender_focus(input_id));
        return;
    }

    if submit && let Ok(measure) = parsed && (1..=9999).contains(&measure) {
        ctx.memory_mut(|m| m.surrender_focus(input_id));
        app.editor.seek_to_measure(measure);
        return;
    }

    app.seek_measure = Some(dialog);
}
