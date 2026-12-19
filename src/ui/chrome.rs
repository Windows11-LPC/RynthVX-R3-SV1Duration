pub(crate) mod edit;
mod file;
mod project;
mod transport;
mod menu;
use super::state::Column;
use crate::{
    app::{App, FileAction},
    model::*,
};
use eframe::egui::*;

pub(crate) fn item(ui: &mut Ui, text: &str, shortcut: &str, enabled: bool) -> bool {
    let response = ui.add_enabled(
        enabled,
        Button::new(text)
            .shortcut_text(super::shortcuts::menu_label(ui.ctx(), shortcut))
            .min_size(vec2(180.0, 22.0)),
    );
    if response.clicked() {
        ui.close();
        true
    } else {
        false
    }
}

pub(crate) fn select_item(ui: &mut Ui, text: &str, selected: bool) -> bool {
    let response = ui.add(
        Button::new(text)
            .selected(selected)
            .min_size(vec2(180.0, 22.0)),
    );
    if response.clicked() {
        ui.close();
        true
    } else {
        false
    }
}

pub(crate) fn checkbox_item(
    ui: &mut Ui,
    value: &mut bool,
    text: &str,
    shortcut: &str,
    enabled: bool,
) -> bool {
    let mut content = Atoms::new(text);
    if !shortcut.is_empty() {
        content.push_right(Atom::grow());
        content.push_right(RichText::new(super::shortcuts::menu_label(ui.ctx(), shortcut)).weak());
    }
    ui.add_enabled(enabled, Checkbox::new(value, content)).clicked()
}

fn section_header(ui: &mut Ui, title: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(crate::i18n::t(title))
            .size(11.0)
            .color(super::theme::MUTED()),
    );
}
/// Menu labels name the platform's primary modifier. Shortcuts are registered
/// with [`Modifiers::COMMAND`], which egui maps to ⌘ on macOS and Ctrl elsewhere,
/// so the hint text has to follow the same mapping.
pub(crate) fn shortcut_text(shortcut: &str) -> String {
    if cfg!(target_os = "macos") {
        shortcut
            .replace("Ctrl+", "⌘")
            .replace("Shift+", "⇧")
            .replace("Alt+", "⌥")
    } else {
        shortcut.to_owned()
    }
}

fn recent_menu(app: &mut App, ui: &mut Ui, ctx: &Context) {
    let enabled = !app.preferences.recent_projects.is_empty();
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button(crate::i18n::t("Open Recent"), |ui| {
            for path in app.preferences.recent_projects.clone() {
                let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
                let exists = path.exists();
                let response = ui
                    .add_enabled(exists, Button::new(name).min_size(vec2(220.0, 22.0)))
                    .on_hover_text(path.display().to_string())
                    .on_disabled_hover_text(crate::lformat!("File does not exist: {}", path.display()));
                if response.clicked() {
                    ui.close();
                    app.request_file(FileAction::OpenPath(path), ctx);
                }
            }
            ui.separator();
            if ui.button(crate::i18n::t("Clear Recent Projects")).clicked() {
                app.preferences.recent_projects.clear();
                ui.close();
            }
        });
    });
}

pub fn menus(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    ctx.data_mut(|data| data.insert_temp(Id::new("shortcut-menu-bindings"), app.preferences.shortcuts.clone()));
    MenuBar::new().ui(ui, |ui| {
        ui.spacing_mut().button_padding = vec2(11.0, 4.0);
        ui.spacing_mut().item_spacing.x = 0.0;
        let condensed = app.host.is_plugin()
            && app
                .host
                .saved_state
                .read()
                .is_ok_and(|s| s.session_configuration.condensed_menu_bar);
        menu::button(ui, crate::i18n::t("File"), |ui| {
            file::menu(app, ui, &ctx);
        });
        if !condensed {
            menu::button(ui, crate::i18n::t("Edit"), |ui| {
                edit_menu_items(app, ui, &ctx);
            });
            menu::button(ui, crate::i18n::t("View"), |ui| {
                view_menu_items(app, ui);
            });
            menu::button(ui, crate::i18n::t("Modify"), |ui| {
                modify_menu_items(app, ui);
            });
            menu::button(ui, crate::i18n::t("Articulation"), |ui| {
                super::instruments::articulation::menu(app, ui);
            });
            menu::button(ui, crate::i18n::t("Auto-Process"), |ui| {
                auto_process_menu_items(app, ui);
            });
            menu::button(ui, crate::i18n::t("Project"), |ui| {
                project::menu(app, ui, &ctx);
            });
            menu::button(ui, crate::i18n::t("Transport"), |ui| {
                transport::menu(app, ui);
            });
            menu::button(ui, crate::i18n::t("Scripts"), |ui| {
                super::scripts::menu(app, ui);
            });
            menu::button(ui, crate::i18n::t("Help"), |ui| {
                if item(ui, crate::i18n::t("About RynthVX"), "", true) {
                    app.about = true;
                }
            });
        } else {
            menu::button(ui, crate::i18n::t("Menu"), |ui| {
                ui.menu_button(crate::i18n::t("Edit"), |ui| {
                    edit_menu_items(app, ui, &ctx);
                });
                ui.menu_button(crate::i18n::t("View"), |ui| {
                    view_menu_items(app, ui);
                });
                ui.menu_button(crate::i18n::t("Modify"), |ui| {
                    modify_menu_items(app, ui);
                });
                ui.menu_button(crate::i18n::t("Articulation"), |ui| {
                    super::instruments::articulation::menu(app, ui);
                });
                ui.menu_button(crate::i18n::t("Auto-Process"), |ui| {
                    auto_process_menu_items(app, ui);
                });
                ui.menu_button(crate::i18n::t("Project"), |ui| {
                    project::menu(app, ui, &ctx);
                });
                ui.menu_button(crate::i18n::t("Transport"), |ui| {
                    transport::menu(app, ui);
                });
                ui.menu_button(crate::i18n::t("Scripts"), |ui| {
                    super::scripts::menu(app, ui);
                });
                if item(ui, crate::i18n::t("About RynthVX"), "", true) {
                    app.about = true;
                }
            });
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            super::plugin_bar::show(app, ui);
        });
    });
}

fn edit_menu_items(app: &mut App, ui: &mut Ui, ctx: &Context) {
    if item(
        ui,
        &crate::lformat!("Undo {}", crate::i18n::message(app.editor.undo_label())),
        "Ctrl+Z",
        app.editor.can_undo(),
    ) {
        app.editor.undo();
    }
    if item(ui, crate::i18n::t("Redo"), "Ctrl+Y", app.editor.can_redo()) {
        app.editor.redo();
    }
    ui.separator();
    if item(ui, crate::i18n::t("Select All"), "Ctrl+A", true) {
        edit::select_all(app);
    }
    ui.checkbox(&mut app.preferences.sync_note_parameters, crate::i18n::t("Sync Parameters with Note Movement"));
    if item(ui, crate::i18n::t("Unselect"), "Esc", true) {
        edit::clear(app);
    }
    let selected = edit::selected(app);
    if item(ui, crate::i18n::t("Delete Selection"), "Delete", selected) {
        edit::delete(app);
    }
    ui.separator();
    if item(ui, crate::i18n::t("Copy"), "Ctrl+C", selected && !app.editor.track_focus) {
        edit::copy(app, ctx);
    }
    if item(ui, crate::i18n::t("Cut"), "Ctrl+X", selected && !app.editor.track_focus) {
        edit::cut(app, ctx);
    }
    if item(ui, crate::i18n::t("Paste"), "Ctrl+V", edit::can_paste(app)) {
        edit::paste(app, ctx);
    }
}

fn view_menu_items(app: &mut App, ui: &mut Ui) {
    ui.checkbox(&mut app.show_time_tracks, crate::i18n::t("Show Tempo and Time Signature Tracks"));
    if ui
        .checkbox(&mut app.view.arrangement_collapsed, crate::i18n::t("Collapse Arrangement"))
        .clicked()
    {
        ui.close();
    }
    ui.checkbox(&mut app.view.arrangement_first, crate::i18n::t("Arrangement Above Piano Roll"));
    ui.separator();
    for column in Column::PANELS {
        let mut active = app.view.columns.contains(&column);
        if ui.checkbox(&mut active, column.label()).clicked() {
            app.view.toggle(column);
        }
    }
    ui.separator();
    if item(ui, crate::i18n::t("Settings"), "", true) {
        app.settings = true;
    }
}

fn modify_menu_items(app: &mut App, ui: &mut Ui) {
    let notes = edit::notes_selected(app);
    let vocal = edit::vocal_notes_selected(app);
    section_header(ui, "Notes");
    if item(ui, crate::i18n::t("Insert Lyrics..."), "Ctrl+L", vocal) {
        super::fill_lyrics::open(app);
    }
    if item(ui, crate::i18n::t("Shift Lyrics to the Right"), "Ctrl+Shift+→", vocal) {
        app.commit_lyric();
        app.editor.shift_lyrics(1);
    }
    if item(ui, crate::i18n::t("Shift Lyrics to the Left"), "Ctrl+Shift+←", vocal) {
        app.commit_lyric();
        app.editor.shift_lyrics(-1);
    }
    ui.separator();
    if item(ui, crate::i18n::t("Reset Phonemes"), "", vocal) {
        app.commit_lyric();
        app.editor.reset_phonemes();
    }
    if item(ui, crate::i18n::t("Reset Pitch"), "", vocal) {
        app.commit_lyric();
        app.editor.reset_pitch();
    }
    if item(ui, crate::i18n::t("Reset Timing and Phonemes"), "", vocal) {
        app.commit_lyric();
        app.editor.reset_timing_and_phonemes();
    }
    if item(ui, crate::i18n::t(edit::mute_label(app)), "Ctrl+M", edit::can_toggle_mute(app)) {
        edit::toggle_mute(app);
    }
    if item(ui, crate::i18n::t("Reset Detuned Notes"), "", notes) {
        app.commit_lyric();
        app.editor.reset_detuned_notes();
    }
    ui.separator();
    section_header(ui, "Parameters");
    if item(ui, crate::i18n::t("Simplify Parameters"), "Alt+S", super::lanes::can_simplify(app)) {
        super::lanes::simplify_selected(app);
    }
    if item(ui, crate::i18n::t("Create Anchor Points"), "Alt+A", vocal) {
        edit::create_anchor_points(app);
    }
    if item(
        ui,
        crate::i18n::t("Trace Pitch into Control Points"),
        "",
        super::modify_dialogs::can_trace_pitch(app),
    ) {
        super::modify_dialogs::open_trace_pitch(app);
    }
    ui.separator();
    section_header(ui, "Score Making");
    if item(ui, crate::i18n::t("Snap to Grid"), "Ctrl+G", edit::can_snap_to_grid(app)) {
        edit::snap_to_grid(app);
    }
    if item(ui, crate::i18n::t("Smart Quantization..."), "", notes) {
        super::modify_dialogs::open_smart_quantize(app);
    }
    if item(ui, crate::i18n::t("Remove Short Silences..."), "", notes) {
        super::modify_dialogs::open_remove_silences(app);
    }
    ui.separator();
    let can_transpose = edit::can_transpose(app);
    if item(ui, crate::i18n::t("Transpose..."), "Ctrl+T", can_transpose) {
        super::modify_dialogs::open_transpose(app);
    }
    if item(ui, crate::i18n::t("Shift Up by one semitone"), "↑", can_transpose) {
        edit::transpose_semitones(app, 1);
    }
    if item(ui, crate::i18n::t("Shift Down by one semitone"), "↓", can_transpose) {
        edit::transpose_semitones(app, -1);
    }
    if item(ui, crate::i18n::t("Shift Up by an Octave"), "Ctrl+↑", can_transpose) {
        edit::transpose(app, true);
    }
    if item(ui, crate::i18n::t("Shift Down by an Octave"), "Ctrl+↓", can_transpose) {
        edit::transpose(app, false);
    }
    ui.separator();
    if item(ui, crate::i18n::t("Merge Groups"), "", app.editor.can_merge_groups()) {
        app.commit_lyric();
        app.editor.merge_selected_groups();
    }
    if item(ui, crate::i18n::t("Unlink Group"), "", edit::can_unlink_groups(app)) {
        edit::unlink_groups(app);
    }
    let can_split_unison = !app.editor.is_editing()
        && app.editor.unison_split_count().is_ok_and(|count| count > 1)
        && app.voice_inventory().and_then(|voice| voice.configuration.as_ref())
            .is_some_and(|config| config.family == crate::synthesis::voice::VoiceFamily::Sv2);
    if item(ui, crate::i18n::t("Split Unison into Tracks"), "", can_split_unison) {
        super::unison_split::open(app);
    }
}

fn auto_process_menu_items(app: &mut App, ui: &mut Ui) {
    section_header(ui, "Melody");
    if item(ui, crate::i18n::t("Ornament Selected Notes..."), "", edit::vocal_notes_selected(app)) {
        super::modify_dialogs::open_ornament(app);
    }
    ui.separator();
    section_header(ui, "AI Retakes");
    super::retakes::commands(app, ui);
    ui.separator();
    section_header(ui, "Audio Analysis");
    let audio_track = app.target_audio_track();
    let can_analyze = audio_track.is_some() && !app.editor.is_editing();
    if item(ui, crate::i18n::t("Extract Notes from Audio..."), "", can_analyze)
        && let Some(track_id) = audio_track
    {
        app.open_extract_notes(track_id, ui.ctx());
    }
    if item(ui, crate::i18n::t("Detect Tempo"), "", can_analyze)
        && let Some(track_id) = audio_track
    {
        app.detect_track_tempo(track_id, ui.ctx());
    }
}
pub fn shortcuts(app: &mut App, ctx: &Context) {
    if app.editor.has_performance_edit() {
        return;
    }
    if app.audio_drag.is_some() {
        return;
    }
    if app.view_pan.is_active() {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            app.view_pan.cancel(ctx);
        }
        return;
    }
    if !ctx.text_edit_focused()
        && app.lyric.is_none()
        && app.gesture.is_none()
        && app.group_gesture.is_none()
        && edit::clipboard_events(app, ctx)
    {
        return;
    }
    if ctx.egui_wants_keyboard_input() || app.lyric.is_some() {
        return;
    }
    let bindings = app.preferences.shortcuts.clone();
    let command = |key, modifiers| bindings.consume(ctx, key, modifiers);
    // COMMAND is ⌘ on macOS and Ctrl elsewhere; matching the platform's
    // primary modifier keeps the registered shortcuts consistent with the
    // hints shown in the menus.
    let ctrl = Modifiers::COMMAND;
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    if matches!(app.gesture, Some(super::piano::Gesture::Anchor(_)))
        && super::piano::anchor_keyboard(app, ctx)
    {
        return;
    }
    if matches!(app.gesture, Some(super::piano::Gesture::Create { .. }))
        && super::instruments::articulation::shortcuts(app, ctx)
    {
        return;
    }
    if app.gesture.is_some() || app.group_gesture.is_some() {
        if command(Key::Escape, Modifiers::NONE) {
            app.editor.cancel();
            app.gesture = None;
            app.group_gesture = None;
        }
        return;
    }
    if command(Key::S, shift) {
        app.save_project(true);
    } else if command(Key::S, ctrl) {
        app.save_project(false);
    }
    if command(Key::I, shift) {
        app.request_file(FileAction::ImportMidi, ctx);
        return;
    }
    if command(Key::N, ctrl) {
        app.request_file(FileAction::New, ctx);
    }
    if command(Key::O, ctrl) {
        app.request_file(FileAction::Open, ctx);
    }
    if command(Key::Z, shift) || command(Key::Y, ctrl) {
        app.editor.redo();
    } else if command(Key::Z, ctrl) {
        app.editor.undo();
    }
    if !super::lanes::parameter_active(app) && !super::phonemes::phoneme_active(app)
        && super::piano::anchor_keyboard(app, ctx) {
        return;
    }
    if super::instruments::articulation::shortcuts(app, ctx) {
        return;
    }
    if command(Key::T, Modifiers::ALT | Modifiers::SHIFT) {
        super::retakes::prune(app);
        return;
    } else if command(Key::T, Modifiers::ALT) {
        super::retakes::create(app, RetakeComponent::All);
        return;
    }
    if command(Key::A, ctrl) {
        edit::select_all(app);
    }
    if command(Key::D, ctrl) {
        edit::duplicate(app);
    }
    if !super::lanes::parameter_active(app) && !super::phonemes::phoneme_active(app)
        && !app.editor.current_track().is_instrument() && app.piano_tool != super::piano::Tool::PitchAnchor && command(Key::L, ctrl) {
        super::fill_lyrics::open(app);
        return;
    }
    if (app.editor.group_focus
        || (!super::lanes::parameter_active(app)
            && !super::phonemes::phoneme_active(app)
            && app.piano_tool != super::piano::Tool::PitchAnchor))
        && command(Key::M, ctrl)
    {
        edit::toggle_mute(app);
    }
    if command(Key::B, ctrl) {
        app.view.toggle(Column::Note);
    }
    if edit::vocal_notes_selected(app) {
        if command(Key::ArrowRight, shift) {
            app.commit_lyric();
            app.editor.shift_lyrics(1);
        }
        if command(Key::ArrowLeft, shift) {
            app.commit_lyric();
            app.editor.shift_lyrics(-1);
        }
        if command(Key::A, Modifiers::ALT) {
            edit::create_anchor_points(app);
        }
    }
    if super::lanes::can_simplify(app) && command(Key::S, Modifiers::ALT) {
        super::lanes::simplify_selected(app);
    }
    if edit::can_snap_to_grid(app) && command(Key::G, ctrl) {
        edit::snap_to_grid(app);
    }
    if edit::can_transpose(app) && command(Key::T, ctrl) {
        super::modify_dialogs::open_transpose(app);
        return;
    }
    if command(Key::ArrowUp, ctrl) {
        edit::transpose(app,true);
    }
    if command(Key::ArrowDown, ctrl) {
        edit::transpose(app,false);
    }
    if command(Key::Delete, Modifiers::NONE) {
        edit::delete(app);
    }
    if command(Key::Escape, Modifiers::NONE) {
        edit::clear(app);
    }
    if command(Key::Num1, Modifiers::ALT) {
        app.piano_tool = super::piano::Tool::NoteSelect;
        app.status.clear();
    }
    if command(Key::Num2, Modifiers::ALT) {
        app.piano_tool = super::piano::Tool::NoteDraw;
        app.status.clear();
    }
    if command(Key::Num3, Modifiers::ALT) {
        app.commit_lyric();
        app.editor.selected.clear();
        app.piano_tool = super::piano::Tool::PitchAnchor;
        app.show_pitch = true;
        app.status.clear();
    }
    if command(Key::Num4, Modifiers::ALT) {
        app.commit_lyric();
        app.piano_tool = super::piano::Tool::PitchDraw;
        app.show_pitch = true;
        app.status.clear();
    }
    if super::lanes::parameter_keyboard(app,ctx) {return;}
    if edit::notes_selected(app) {
        for (key, delta) in [(Key::ArrowUp, 1), (Key::ArrowDown, -1)] {
            if command(key, Modifiers::NONE) {
                edit::transpose_semitones(app, delta);
            }
        }
    }
    for (key, direction) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
        if command(key, Modifiers::NONE) {
            app.editor.move_playhead_measure(direction);
        }
    }
}
