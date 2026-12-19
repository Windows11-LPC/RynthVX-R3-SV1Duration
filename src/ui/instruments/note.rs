use crate::{
    app::App,
    model::RetakeComponent,
    ui::retakes,
};
use eframe::egui::*;

mod cards;
mod header;
mod takes;
pub(in crate::ui) use header::{HEIGHT as HEADER_HEIGHT, show as show_header};
use cards::show as cards;
pub fn show(app: &mut App, ui: &mut Ui) {
    super::section(ui, crate::i18n::t("AI Retakes"), |ui| {
        let enabled = !app.editor.selected.is_empty()
            && app.editor.active_ref().is_some()
            && !app.editor.is_editing();
        let choice = ui
            .add_enabled_ui(enabled, |ui| {
                cards(
                    ui,
                    [
                        (
                            "PITCH",
                            include_bytes!("../../../assets/icons/rinstx/pitch.svg"),
                        ),
                        (
                            "TIMBRE",
                            include_bytes!("../../../assets/icons/rinstx/timbre.svg"),
                        ),
                        (
                            "BOTH",
                            include_bytes!("../../../assets/icons/rinstx/both.svg"),
                        ),
                    ],
                )
            })
            .inner;
        if let Some(i) = choice {
            retakes::create(
                app,
                [
                    RetakeComponent::Pitch,
                    RetakeComponent::Timbre,
                    RetakeComponent::PitchAndTimbre,
                ][i],
            );
        }
        takes::show(app, ui);
    });
    super::section(ui, crate::i18n::t("AI Rewrites"), |ui| {
        let choice = ui
            .add_enabled_ui(super::rewrite::enabled(app), |ui| {
                cards(
                    ui,
                    [
                        (
                            "ARTIC.",
                            include_bytes!("../../../assets/icons/rinstx/arrange.svg"),
                        ),
                        (
                            "DYNAMICS",
                            include_bytes!("../../../assets/icons/rinstx/dynamics-pattern.svg"),
                        ),
                        (
                            "BOTH",
                            include_bytes!("../../../assets/icons/rinstx/both.svg"),
                        ),
                    ],
                )
            })
            .inner;
        if let Some(index) = choice {
            use crate::synthesis::instruments::rewrite::Kind;
            super::rewrite::start(
                app,
                ui.ctx(),
                [Kind::Articulation, Kind::Dynamics, Kind::Both][index],
            );
        }
    });
    let reference = app
        .editor
        .active_ref()
        .unwrap_or(&app.editor.current_track().main_ref);
    if crate::synthesis::instruments::players(reference).is_ok_and(|count| count > 1) {
        super::section(ui, crate::i18n::t("Ensemble Spread"), |ui| {
            super::ensemble::spread(app, ui);
        });
    }
    super::section(ui, crate::i18n::t("Vibrato"), |ui| {
        super::controls::vibrato(app, ui);
    });
    super::articulation::panels(app, ui);
}
