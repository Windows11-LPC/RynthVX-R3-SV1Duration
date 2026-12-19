use crate::{
    app::App,
    ui::{
        icons::{Icon, IconButton},
        retakes,
    },
};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let selection = app.editor.retake_selection().ok().flatten();
    // 111c1a0: a 32-pixel selector row with the two navigation buttons.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.spacing_mut().interact_size.y = 32.0;
        let width = (ui.available_width() - 70.0).max(1.0);
        let label = selection.as_ref().map_or_else(
            || crate::i18n::t("Default Take").to_owned(),
            |value| {
                value.active_take_id.map_or_else(
                    || crate::i18n::t("Multiple Takes").to_owned(),
                    retakes::label,
                )
            },
        );
        ui.add_enabled_ui(selection.is_some() && !app.editor.is_editing(), |ui| {
            crate::ui::theme::dropdown("instrument-retake-choice")
                .width(width)
                .wrap_mode(TextWrapMode::Truncate)
                .selected_text(label)
                .show_ui(ui, |ui| {
                    if let Some(selection) = &selection {
                        retakes::choices(app, ui, selection);
                    }
                });
        });
        for (direction, icon, label) in [
            (-1, Icon::ChevronLeft, "Previous Take"),
            (1, Icon::ChevronRight, "Next Take"),
        ] {
            let enabled = !app.editor.is_editing()
                && selection
                    .as_ref()
                    .is_some_and(|value| value.can_step(direction));
            if ui
                .add_enabled(
                    enabled,
                    IconButton::new(icon, crate::i18n::t(label))
                        .framed()
                        .size(vec2(32.0, 32.0)),
                )
                .clicked()
            {
                retakes::step(app, direction);
            }
        }
    });
}
