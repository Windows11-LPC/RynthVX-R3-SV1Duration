use super::{checkbox_item, item, section_header};
use crate::app::App;
use eframe::egui::*;

pub(super) fn menu(app: &mut App, ui: &mut Ui) {
    section_header(ui, "Playback");
    let playing = app.editor.transport.playing;
    if item(ui, crate::i18n::t("Play"), "Space", !playing) {
        app.editor.transport.play();
    }
    if item(ui, crate::i18n::t("Record"), "R", !app.recording.has_dialog() && (app.recording.active() || !app.editor.current_track().is_instrumental())) {
        app.toggle_midi_recording();
    }
    if item(ui, crate::i18n::t("Pause"), "Space", playing) {
        app.stop_midi_recording(true);
        app.editor.transport.pause();
    }
    if item(ui, crate::i18n::t("Stop"), "Ctrl+Space", true) {
        app.stop_midi_recording(true);
        app.editor.transport.stop();
    }
    if checkbox_item(
        ui,
        &mut app.editor.transport.looping,
        crate::i18n::t("Loop Playback"),
        "Alt+L",
        true,
    ) {
        app.preferences.looping = app.editor.transport.looping;
    }
    let can_loop_selection = app.editor.selected_notes_span().is_some();
    if item(
        ui,
        crate::i18n::t("Loop Over Selected Notes"),
        "",
        can_loop_selection,
    ) && app.editor.loop_over_selected_notes().is_some()
    {
        app.preferences.looping = true;
    }
    let mut metronome = app.synthesis.metronome_enabled();
    if checkbox_item(ui, &mut metronome, crate::i18n::t("Metronome"), "Alt+M", true) {
        app.synthesis.set_metronome(metronome);
        app.preferences.metronome = metronome;
    }
    ui.checkbox(
        &mut app.preferences.follow_playhead,
        crate::i18n::t("Follow Playhead"),
    );

    ui.separator();
    section_header(ui, "Position");
    if item(ui, crate::i18n::t("Seek to the Beginning"), "", true) {
        app.editor.transport.position = 0;
    }
    if item(ui, crate::i18n::t("Seek to the End"), "Ctrl+End", true) {
        app.editor.transport.position = app.editor.project.end();
    }
    if item(ui, crate::i18n::t("Seek to Measure..."), "", true) {
        crate::ui::transport::seek_measure::open(app);
    }
    if item(ui, crate::i18n::t("Move Playhead Forward"), "→", true) {
        app.editor.move_playhead_measure(1);
    }
    if item(ui, crate::i18n::t("Move Playhead Backward"), "←", true) {
        app.editor.move_playhead_measure(-1);
    }
}
