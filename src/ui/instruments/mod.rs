pub mod dynamics;
pub mod lanes;
mod effects;
mod ensemble;
pub(crate) use effects::room::{apply_link as link_room_settings,linked as room_settings_linked};
mod controls;
mod smart;
pub(crate) use smart::articulations as effective_articulations;
pub mod articulation;
pub use articulation::toolbar as articulation_toolbar;
mod manager;
mod manager_card;
mod removal;
mod mixer;
mod note;
pub mod rewrite;
mod panel;
mod selector;
mod settings;
pub mod visuals;
use crate::{
    app::App,
    ui::{icons::Icon, state::Column},
};
pub use effects::show as effects_panel;
pub(crate) use effects::finish_frame as finish_effects_frame;
pub use manager::content as manager_content;
pub use mixer::dialog as mixer_dialog;
pub use mixer::show as mixer_panel;
pub use note::show as note_panel;
pub(super) use note::{HEADER_HEIGHT as NOTES_HEADER_HEIGHT, show_header as notes_header};
pub use panel::show as track_panel;
pub use selector::{popup, waveform_picker};

pub fn label(column: Column) -> &'static str {
    crate::i18n::t(match column {
        Column::Voice => "Track",
        Column::Note => "Notes",
        Column::Dictionary => "Mic Mixer",
        Column::Effects => "Effects",
        Column::Render => "Render",
        _ => return column.label(),
    })
}
pub fn icon(column: Column) -> Icon {
    match column {
        Column::Voice => Icon::Instrument,
        Column::Dictionary => Icon::MicMixer,
        Column::Effects => Icon::Effects,
        _ => column.icon(),
    }
}
pub(crate) fn current(app: &App) -> Option<&crate::synthesis::instruments::Entry> {
    app.synthesis
        .instruments
        .for_track(app.editor.current_track())
}

fn unavailable_versions(
    ui: &mut eframe::egui::Ui,
    instruments: &crate::synthesis::instruments::Instruments,
    database_id: &str,
) {
    for failure in &instruments.catalog.unavailable {
        if failure.selection.database_id == database_id
            && instruments.entry(&failure.selection).is_none()
        {
            let label = format!("{} · {}", failure.selection.revision, crate::i18n::t("Failed to load"));
            ui.add_enabled(false, eframe::egui::Button::selectable(false, label))
                .on_disabled_hover_text(failure.errors.join("\n"));
        }
    }
}
fn section(ui: &mut eframe::egui::Ui, title: &str, content: impl FnOnce(&mut eframe::egui::Ui)) {
    use eframe::egui::*;
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        ui.next_widget_position().y,
        Stroke::new(1.0, crate::ui::theme::EDGE()),
    );
    Frame::new().inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 10.0;
        CollapsingHeader::new(RichText::new(title).font(crate::ui::theme::section_title_font()))
            .default_open(true)
            .show_unindented(ui, content);
    });
}
fn native_label(key: &str) -> &str {
    let value = crate::i18n::t(key);
    for prefix in ["Articulation_", "Technique_", "Mic_", "Reverb_", "Effects_"] {
        if let Some(value) = value.strip_prefix(prefix) {
            return value;
        }
    }
    value
}
