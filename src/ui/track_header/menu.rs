use crate::{app::App, model::Track, ui};
use eframe::egui::*;

pub fn show(app: &mut App, ui: &mut Ui, track: &Track) {
    if !app.editor.selected_tracks.contains(&track.id) {
        app.editor.select_track_header(track.id, false, false);
    }
    app.editor.track_focus = true;
    if !track.is_instrumental() {
        let label = if track.is_instrument() {
            "Switch to Voice Track"
        } else {
            "Switch to Instrument Track"
        };
        if ui.button(crate::i18n::t(label)).clicked() {
            app.commit_lyric();
            if let Err(error) = app.editor.switch_track_type(track.id, &app.preferences.editor.default_lyrics) {
                app.error = Some(error);
            }
            ui.close();
        }
        ui.separator();
    }
    for (label, unlinked) in [("Duplicate Track", false), ("Duplicate Track (Unlinked)", true)] {
        if ui.button(crate::i18n::t(label)).clicked() {
            app.commit_lyric();
            app.editor.duplicate_tracks(unlinked);
            ui.close();
        }
    }
    ui.separator();
    if ui.button(crate::i18n::t("Rename Track...")).clicked() {
        ui::rename::start_track(app, track.id, &track.name);
        ui.close();
    }
    ui::instrumental::create_menu(app, ui);
    ui::rocoflex::track_menu(app, ui, track);
    for (enabled, direction, label) in [
        (app.editor.can_move_tracks(track.id, -1), -1, "Move Track Up"),
        (app.editor.can_move_tracks(track.id, 1), 1, "Move Track Down"),
    ] {
        if ui.add_enabled(enabled, Button::new(crate::i18n::t(label))).clicked() {
            app.editor.move_tracks(track.id, direction);
            ui.close();
        }
    }
    if app.host.is_plugin() && app.host.channel_layout().per_track_routing() {
        let layout = app.host.channel_layout();
        let current = track.output_bus().min(layout.max_track_outputs().saturating_sub(1));
        ui.menu_button(
            crate::lformat!("Output Bus ({})", layout.output_slot_label(current)),
            |ui| {
                for slot in 0..layout.max_track_outputs() {
                    if ui
                        .selectable_label(slot == current, layout.output_slot_label(slot))
                        .clicked()
                    {
                        if let Some(t) = app.editor.project.tracks.iter_mut().find(|t| t.id == track.id) {
                            t.set_output_bus(slot);
                        }
                        app.editor.revision = app.editor.revision.wrapping_add(1);
                        app.host.push_command(crate::plugin::HostCommand::MarkStateDirty);
                        ui.close();
                    }
                }
            },
        );
    }
    ui.separator();
    if ui.add_enabled(!app.editor.selected_tracks.is_empty(), Button::new(crate::i18n::t("Delete Track"))).clicked() {
        app.commit_lyric();
        app.editor.delete_tracks();
        ui.close();
    }
    ui.separator();
    if let Some(color) = ui::track_color::picker(ui, track.disp_color) {
        app.commit_lyric();
        app.editor.set_track_color(track.id, color);
        ui.close();
    }
}
