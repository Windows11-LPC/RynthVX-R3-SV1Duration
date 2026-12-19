use super::{checkbox_item, item, section_header, select_item};
use crate::{
    app::App,
    synthesis::voice::VoiceFamily,
    ui::voice_library,
};
use eframe::egui::*;

pub(super) fn menu(app: &mut App, ui: &mut Ui, ctx: &Context) {
    section_header(ui, "Tracks");
    let mut muted = app.editor.current_track_muted();
    if checkbox_item(ui, &mut muted, crate::i18n::t("Current Track: Mute"), "", true) {
        app.editor.toggle_current_track_mute();
    }
    let mut soloed = app.editor.current_track_soloed();
    if checkbox_item(ui, &mut soloed, crate::i18n::t("Current Track: Solo"), "", true) {
        app.editor.toggle_current_track_solo();
    }
    if item(ui, crate::i18n::t("Current Track: Reset Mixer"), "", true) {
        app.editor.reset_current_track_mixer();
    }
    ui.separator();
    if item(ui, crate::i18n::t("Add Voice Track..."), "", true) {
        app.editor.add_track();
    }
    if item(ui, crate::i18n::t("Add Instrument Track..."), "", true) {
        app.editor.add_instrument_track();
    }
    if item(ui, crate::i18n::t("Add Audio Track..."), "", true) {
        app.import_audio(None, ctx);
    }
    go_to_track_menu(app, ui);

    ui.separator();
    section_header(ui, "Groups");
    let has_notes_space = !app.editor.current_track().is_instrumental();
    if item(ui, crate::i18n::t("Insert New Group at Playhead"), "", has_notes_space) {
        app.editor.add_group();
    }
    if app.editor.current_track().is_instrument()
        && item(ui, crate::i18n::t("Select Instrument"), "", true) {
        app.view.open(crate::ui::state::Column::Voice);
        app.resource_picker_requested = true;
    }
    set_voice_menu(app, ui);
    go_to_group_menu(app, ui);
}

fn go_to_track_menu(app: &mut App, ui: &mut Ui) {
    let tracks: Vec<(crate::model::EntityId, String)> = app
        .editor
        .project
        .tracks
        .iter()
        .map(|track| (track.id, track.name.clone()))
        .collect();
    let current = app.editor.track;
    let has_prev = app.editor.adjacent_track(-1).is_some();
    let has_next = app.editor.adjacent_track(1).is_some();

    ui.menu_button(crate::i18n::t("Go to Track"), |ui| {
        if item(ui, crate::i18n::t("Go to the Previous Track"), "", has_prev) {
            app.editor.go_to_adjacent_track(-1);
        }
        if item(ui, crate::i18n::t("Go to the Next Track"), "", has_next) {
            app.editor.go_to_adjacent_track(1);
        }
        if !tracks.is_empty() {
            ui.separator();
            ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for (id, name) in tracks {
                    if select_item(ui, &name, id == current) {
                        app.editor.go_to_track(id);
                    }
                }
            });
        }
    });
}

fn set_voice_menu(app: &mut App, ui: &mut Ui) {
    let track = app.editor.current_track();
    let enabled = !track.is_instrumental() && !track.is_instrument();
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button(crate::i18n::t("Set Voice"), |ui| {
            if item(ui, crate::i18n::t("Select a Voice..."), "", true) {
                app.view.open(crate::ui::state::Column::Voice);
                app.resource_picker_requested = true;
            }
            let selected = app.voice_selection();
            if item(ui, crate::i18n::t("Manage Voices"), "", true) {
                app.voice_manager = true;
            }
            if item(ui, crate::i18n::t("Unload the Voice"), "", app.has_voice()) {
                app.unload_voice();
            }
            let catalog = app.synthesis.library.catalog();
            let entries = voice_library::selector::representative_entries(
                catalog,
                selected.as_ref(),
                true,
            );
            let mut modern = Vec::new();
            let mut legacy = Vec::new();
            for entry in entries {
                let selection = entry.selection();
                let label = entry.localized_display_name().to_owned();
                let is_modern = matches!(
                    entry.family,
                    Some(VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible)
                );
                if is_modern {
                    modern.push((label, selection));
                } else {
                    legacy.push((label, selection));
                }
            }
            if !modern.is_empty() || !legacy.is_empty() {
                ui.separator();
                ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    for (label, selection) in modern {
                        let active = selected.as_ref() == Some(&selection);
                        if select_item(ui, &label, active) {
                            app.select_voice(selection);
                        }
                    }
                    if !legacy.is_empty() {
                        ui.separator();
                        section_header(ui, "Version 1 Voices");
                        for (label, selection) in legacy {
                            let active = selected.as_ref() == Some(&selection);
                            if select_item(ui, &label, active) {
                                app.select_voice(selection);
                            }
                        }
                    }
                });
            }
        });
    });
}

fn go_to_group_menu(app: &mut App, ui: &mut Ui) {
    let track = app.editor.current_track();
    let refs: Vec<(crate::model::EntityId, String)> = if track.is_instrumental() {
        Vec::new()
    } else {
        track
            .visible_references()
            .enumerate()
            .map(|(index, reference)| {
                let name = app
                    .editor
                    .project
                    .group(&reference.group_id)
                    .map(|g| track.group_display_name(g).into_owned())
                    .unwrap_or_else(|| crate::i18n::t("Untitled Group").to_owned());
                (reference.id, format!("{}: {}", index + 1, name))
            })
            .collect()
    };
    let track_id = track.id;
    let active_ref = app.editor.reference;
    let enabled = !track.is_instrumental() && !refs.is_empty();
    let has_prev = app.editor.adjacent_group(-1).is_some();
    let has_next = app.editor.adjacent_group(1).is_some();

    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button(crate::i18n::t("Go to Group"), |ui| {
            if item(ui, crate::i18n::t("Go to the Previous Group"), "", has_prev) {
                app.editor.go_to_adjacent_group(-1);
            }
            if item(ui, crate::i18n::t("Go to the Next Group"), "", has_next) {
                app.editor.go_to_adjacent_group(1);
            }
            if !refs.is_empty() {
                ui.separator();
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for (id, label) in refs {
                        if select_item(ui, &label, Some(id) == active_ref) {
                            app.editor.select_reference(track_id, id);
                        }
                    }
                });
            }
        });
    });
}
