use eframe::egui::*;
use rynthvx::storage::sv1_migration::Sv1MigrationOptions;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConversionAction {
    Cancel,
    ImportWithoutChanges,
    ApplyChanges,
}

/// Renders the R2 "Project Conversion" dialog.
pub fn dialog(ctx: &Context, options: &mut Sv1MigrationOptions, remember: &mut bool) -> Option<ConversionAction> {
    let mut action = None;
    let modal = Modal::new(Id::new("sv1-project-conversion"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .corner_radius(4)
                .inner_margin(24),
        )
        .show(ctx, |ui| {
            ui.set_width(480.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.heading(crate::i18n::t("Project Conversion"));
            ui.label(crate::i18n::t(
                "This project was created with Synthesizer V Studio 1. If you plan to use R3 voice banks, you may want to update its pitch and expression settings.",
            ));
            ui.add_space(2.0);
            ui.label(crate::i18n::t("Choose which changes to apply:"));

            let items = [
                (
                    &mut options.convert_manual_mode,
                    "Convert Manual mode to Rigid/Stable mode",
                ),
                (
                    &mut options.convert_manual_pitch,
                    "Convert Manual mode pitch into Control Points",
                ),
                (
                    &mut options.convert_pitch_deviation,
                    "Convert Pitch Deviation into Control Curves",
                ),
                (&mut options.reset_ai_retakes, "Reset AI Retakes"),
                (&mut options.remap_tension, "Remap Tension parameters"),
                (
                    &mut options.reset_phoneme_strength,
                    "Reset Phoneme Strength",
                ),
            ];
            for (flag, label) in items {
                ui.checkbox(flag, crate::i18n::t(label));
            }

            ui.add_space(6.0);
            ui.checkbox(remember, crate::i18n::t("Do Not Ask Again for This Project"));
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let accent = crate::ui::theme::accent(ui);
                let apply_btn = Button::new(
                    RichText::new(crate::i18n::t("Apply Changes")).color(crate::ui::theme::CANVAS()),
                )
                .corner_radius(4);
                if crate::ui::prompt::action_button(ui, apply_btn, vec2(128.0, 30.0), true, accent)
                    .clicked()
                {
                    action = Some(ConversionAction::ApplyChanges);
                }
                let import_btn =
                    Button::new(crate::i18n::t("Import Without Changes")).corner_radius(4);
                if crate::ui::prompt::action_button(
                    ui,
                    import_btn,
                    vec2(180.0, 30.0),
                    true,
                    crate::ui::theme::BUTTON(),
                )
                .clicked()
                {
                    action = Some(ConversionAction::ImportWithoutChanges);
                }
            });
        });

    if modal.is_top_modal && !modal.any_popup_open {
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            action = Some(ConversionAction::Cancel);
        } else if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) {
            action = Some(ConversionAction::ApplyChanges);
        }
    }
    action
}
