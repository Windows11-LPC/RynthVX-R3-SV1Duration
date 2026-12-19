pub mod about;
pub mod arrangement;
pub mod arrangement_tracks;
pub mod chrome;
mod card;
pub mod extract_notes;
pub mod fill_lyrics;
pub mod first_run;
pub mod group_edit;
pub mod group_geometry;
pub mod icons;
pub mod instrumental;
pub mod instruments;
mod lane_tabs;
mod language_picker;
mod graph_surface;
mod graph_points;
mod knob;
pub(crate) mod slider;
pub mod lanes;
pub mod midi_import;
mod import_tracks;
pub mod musicxml_import;
pub mod recording;
pub mod modify_dialogs;
pub mod unison_split;
pub mod panels;
pub mod piano;
pub mod plugin_bar;
mod render_progress;
pub mod phonemes;
mod phoneme_candidates;
mod phoneme_alphabet;
pub mod prompt;
pub(crate) mod pipeline_diagnostics;
pub(crate) mod popup;
pub mod presets;
pub mod product_removal;
pub mod resource_manager;
mod resource_picker;
pub mod rename;
mod rendering_hint;
pub mod rocoflex;
mod rocoflex_gpu;
mod rocoflex_input;
mod rocoflex_presentation;
mod rocoflex_surface;
mod rocoflex_viewport;
pub mod retakes;
pub mod scale;
pub mod scripts;
pub mod scrollbars;
pub(crate) mod shortcuts;
pub mod settings;
pub mod library_install;
pub mod missing_voices;
pub mod sv1_migration;
pub mod state;
pub mod synthesis;
pub(crate) mod contextual_tooltips;
pub(crate) mod control_hints;
pub mod tempo_input;
pub mod theme;
pub mod time_edit;
pub mod time_tracks;
pub mod timeline;
pub mod tool_rail;
mod track_color;
pub mod track_header;
pub mod transport;
pub mod view_pan;
pub mod voice_finetuning;
pub mod voice_library;
pub mod workspace;

use eframe::egui::*;
pub fn parameter_label(parameter: &crate::model::Parameter) -> std::borrow::Cow<'_,str> {
    if let crate::model::Parameter::Experimental{key,label}=parameter {
        if key.starts_with("ddsPhoneMix_") {return format!("{} {label}",crate::i18n::t("Mix phoneme")).into();}
        if let Some((component,name))=key.strip_prefix("vocalModeComponent_").and_then(|v|v.split_once(':')) {
            let lane=match component {"pitch"=>"Pitch","timbre"=>"Timbre",_=>"Pronun."};
            return format!("{name} · {}",crate::i18n::t(lane)).into();
        }
        if key.starts_with("voiceBlend_") {
            return format!("{} · {}",crate::i18n::t("Voice blend offset"),label.split_once(" · ").map_or(label.as_str(),|(_,tail)|tail)).into();
        }
    }
    if matches!(parameter,crate::model::Parameter::VocalMode(_)) {parameter.label().into()}
    else {crate::i18n::t(parameter.label()).into()}
}
pub fn child(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().id(Id::new(id)).max_rect(rect));
    child.set_clip_rect(ui.clip_rect().intersect(rect));
    child
}
pub fn label(ui: &Ui, pos: Pos2, text: impl ToString, color: Color32) {
    ui.painter().text(
        pos,
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(12.0),
        color,
    );
}

const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

pub fn pitch_class_name(pitch: i32) -> &'static str {
    NOTE_NAMES[pitch.rem_euclid(12) as usize]
}

pub fn pitch_name(pitch: i32) -> String {
    format!("{}{}", pitch_class_name(pitch), pitch.div_euclid(12) - 1)
}

pub fn section_title(ui: &mut Ui, text: &str, payload: state::DragPayload) -> Response {
    let response = ui.add(
        Label::new(
            RichText::new(text)
                .font(theme::section_title_font())
                .color(theme::TEXT()),
        )
        .selectable(false)
        .sense(Sense::drag()),
    );
    response.dnd_set_drag_payload(payload);
    response.on_hover_cursor(CursorIcon::Default)
}
