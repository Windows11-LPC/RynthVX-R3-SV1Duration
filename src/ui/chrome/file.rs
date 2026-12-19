use super::{item, recent_menu};
use crate::app::{App, FileAction, MidiImportMode};
use eframe::egui::*;

pub(super) fn menu(app: &mut App, ui: &mut Ui, ctx: &Context) {
    if item(ui, crate::i18n::t("New"), "Ctrl+N", true) {
        app.request_file(FileAction::New, ctx);
    }
    if item(ui, crate::i18n::t("Open..."), "Ctrl+O", true) {
        app.request_file(FileAction::Open, ctx);
    }
    recent_menu(app, ui, ctx);
    ui.separator();
    if item(ui, crate::i18n::t("Save"), "Ctrl+S", true) {
        app.save_project(false);
    }
    if item(ui, crate::i18n::t("Save As..."), "Ctrl+Shift+S", app.can_save_project_as()) {
        app.save_project(true);
    }
    if app.host.is_plugin() {
        ui.separator();
        let in_host = app.host.saves_inside_host();
        if item(
            ui,
            crate::i18n::t("Save Inside Host"),
            if in_host { "✓" } else { "" },
            true,
        ) {
            app.save_inside_host();
        }
        if item(ui, crate::i18n::t("Save to External File..."), "", true) {
            app.save_to_external_file();
        }
        if item(ui, crate::i18n::t("Reload Project"), "", true) {
            app.reload_external_project();
        }
        ui.separator();
        if item(ui, crate::i18n::t("Reset Window Size"), "", true) {
            app.reset_plugin_window_size();
        }
        let condensed = app
            .host
            .saved_state
            .read()
            .is_ok_and(|s| s.session_configuration.condensed_menu_bar);
        if item(
            ui,
            crate::i18n::t("Condensed Menu Bar"),
            if condensed { "✓" } else { "" },
            true,
        ) {
            if let Ok(mut saved) = app.host.saved_state.write() {
                saved.session_configuration.condensed_menu_bar = !condensed;
            }
            app.host.push_command(crate::plugin::HostCommand::MarkStateDirty);
        }
    }
    ui.separator();
    if item(ui, crate::i18n::t("Import..."), "Ctrl+Shift+I", true) {
        app.request_file(FileAction::ImportMidi, ctx);
    }
    if item(ui, crate::i18n::t("Import as Tracks..."), "", true) {
        app.begin_midi_import(MidiImportMode::Tracks, ctx);
    }
    if item(ui, crate::i18n::t("Import Audio..."), "", true) {
        app.import_audio(None, ctx);
    }
    export_menu(app, ui);
    ui.separator();
    if item(ui, crate::i18n::t("Open Recovery Folder"), "", true) {
        app.open_recovery_folder();
    }
}

fn export_menu(app: &mut App, ui: &mut Ui) {
    ui.menu_button(crate::i18n::t("Export"), |ui| {
        if item(ui, crate::i18n::t("Render Panel (Export as Audio)"), "", true) {
            app.open_render_panel();
        }
        if item(ui, crate::i18n::t("Export as Midi..."), "", true) {
            app.export_midi();
        }
        let can_ust = app.can_export_current_group_ust();
        if item(ui, crate::i18n::t("Export current group as UST..."), "", can_ust) {
            app.export_current_group_ust();
        }
    });
}
