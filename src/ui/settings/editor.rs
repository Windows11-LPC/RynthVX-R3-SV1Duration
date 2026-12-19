mod preferences;
use super::widgets::*;
use crate::app::App;
use eframe::egui::*;
pub use preferences::{
    EditorPreferences, EraseBehavior, GroupPaste, ImportCleanupHandling, PastePosition, WheelModifier,
};

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    use rynthvx::storage::sv1_migration::Sv1ProjectHandling;
    section(ui, crate::i18n::t("Projects"));
    row(ui, crate::i18n::t("Opening SV1 Projects"), |ui| {
        choose(
            ui,
            "sv1-project-handling",
            &mut app.preferences.editor.sv1_project_handling,
            &[
                (Sv1ProjectHandling::NeverMigrate, "Never Migrate"),
                (Sv1ProjectHandling::AlwaysMigrate, "Always Migrate"),
                (Sv1ProjectHandling::AlwaysAsk, "Always Ask"),
            ],
        );
    });
    row(ui, crate::i18n::t("Short Silences and Overlaps on Import"), |ui| {
        choose(
            ui,
            "import-overlap-handling",
            &mut app.preferences.editor.import_overlap_handling,
            &[
                (ImportCleanupHandling::AlwaysAsk, "Always Ask"),
                (ImportCleanupHandling::AlwaysCleanUp, "Clean Up Automatically"),
                (ImportCleanupHandling::KeepManual, "Process Manually"),
            ],
        );
    });
    section(ui, crate::i18n::t("Transport"));
    toggle(
        ui,
        crate::i18n::t("Follow Playheads During Playback"),
        &mut app.preferences.follow_playhead,
    );
    toggle(
        ui,
        crate::i18n::t("Snap Playhead to the Grid"),
        &mut app.preferences.editor.snap_playhead,
    );
    section(ui, crate::i18n::t("Navigation"));
    let settings = &mut app.preferences.editor;
    row(ui, crate::i18n::t("Horizontal Scroll Speed"), |ui| {
        let mut percent = settings.horizontal_scroll_speed * 100.0;
        if crate::ui::slider::value(
            ui, "horizontal-scroll-speed", &mut percent, 25.0, 400.0, 100.0, 5.0, "%",
        ).changed() {
            settings.horizontal_scroll_speed = percent / 100.0;
        }
    });
    for (index, label) in [
        "Horizontal Navigation",
        "Horizontal Zooming",
        "Vertical Navigation",
    ]
    .into_iter()
    .enumerate()
    {
        let mut bindings = [
            settings.horizontal_navigation,
            settings.horizontal_zoom,
            settings.vertical_navigation,
        ];
        let previous = bindings[index];
        row(ui, crate::i18n::t(label), |ui| {
            choose(
                ui,
                label,
                &mut bindings[index],
                &[
                    (WheelModifier::None, "Mouse Wheel"),
                    (WheelModifier::Control, "Ctrl + Mouse Wheel"),
                    (WheelModifier::Shift, "Shift + Mouse Wheel"),
                ],
            );
        });
        if bindings[index] != previous {
            for other in 0..bindings.len() {
                if other != index && bindings[other] == bindings[index] {
                    bindings[other] = previous;
                }
            }
            [
                settings.horizontal_navigation,
                settings.horizontal_zoom,
                settings.vertical_navigation,
            ] = bindings;
        }
        let reversed = match index {
            0 => &mut settings.horizontal_navigation_reversed,
            1 => &mut settings.horizontal_zoom_reversed,
            _ => &mut settings.vertical_navigation_reversed,
        };
        toggle(ui, crate::i18n::t("Reversed"), reversed);
    }
    toggle_hint(
        ui,
        crate::i18n::t("2D Mouse Wheel for Scrolling"),
        Some(crate::i18n::t(
            "Use a 2D mouse wheel or a trackpad to simultaneously scroll in both directions.",
        )),
        &mut app.preferences.editor.two_dimensional_scroll,
    );
    section(ui, crate::i18n::t("Notes"));
    toggle(
        ui,
        crate::i18n::t("Prevent Note Overlap During Resizing"),
        &mut app.preferences.prevent_note_overlap_resize,
    );
    toggle(
        ui,
        crate::i18n::t("Prevent Note Overlap During Dragging/Note Creation"),
        &mut app.preferences.prevent_note_overlap_drag,
    );
    row(ui, crate::i18n::t("Default Pasting Behavior"), |ui| {
        choose(
            ui,
            "note-pasting",
            &mut app.preferences.editor.paste_position,
            &[
                (PastePosition::NotSet, "Not Set"),
                (PastePosition::Playhead, "Paste at Playhead"),
                (
                    PastePosition::ScreenPosition,
                    "Paste at the Same Screen Position",
                ),
            ],
        );
    });
    row(ui, crate::i18n::t("Default Lyrics"), |ui| {
        text_field(
            ui,
            TextEdit::singleline(&mut app.preferences.editor.default_lyrics)
                .desired_width(ui.available_width()),
        );
    });
    row(ui, crate::i18n::t("Note Default Pitch Mode"), |ui| {
        choose(
            ui,
            "default-pitch-mode",
            &mut app.preferences.editor.default_rap,
            &[(false, "Sing"), (true, "Rap")],
        );
    });
    toggle(
        ui,
        crate::i18n::t("Play Tone When Moving a Note"),
        &mut app.preferences.editor.play_note_tone,
    );
    toggle(
        ui,
        crate::i18n::t("Reset Pitch When Switching to Manual Mode (SV1)"),
        &mut app.preferences.editor.reset_pitch_to_manual,
    );
    toggle(
        ui,
        crate::i18n::t("Reset Pitch When Switching from Manual Mode (SV1)"),
        &mut app.preferences.editor.reset_pitch_from_manual,
    );
    toggle(
        ui,
        crate::i18n::t("Show Silence Indicators"),
        &mut app.preferences.show_silence_indicators,
    );
    toggle_hint(
        ui,
        crate::i18n::t("Show Instrument Note Names"),
        Some(crate::i18n::t("Show pitch names such as C2 and F2 on instrument notes in the Piano Roll.")),
        &mut app.preferences.editor.show_instrument_note_names,
    );
    toggle(
        ui,
        crate::i18n::t("Split Lyrics by Spaces"),
        &mut app.preferences.editor.split_lyrics_by_spaces,
    );
    section(ui, crate::i18n::t("Groups"));
    row(ui, crate::i18n::t("Pasting Groups"), |ui| {
        choose(
            ui,
            "group-pasting",
            &mut app.preferences.editor.group_paste,
            &[
                (GroupPaste::Copies, "Separate Copies"),
                (GroupPaste::Linked, "Linked Groups"),
                (GroupPaste::NotSet, "Always Ask"),
            ],
        );
    });
    toggle(
        ui,
        crate::i18n::t("Prevent Group Overlap During Resizing"),
        &mut app.preferences.editor.prevent_group_overlap_resize,
    );
    toggle(
        ui,
        crate::i18n::t("Prevent Group Overlap During Dragging"),
        &mut app.preferences.editor.prevent_group_overlap_drag,
    );
    section(ui, crate::i18n::t("Parameters"));
    row(ui, crate::i18n::t("Parameter Erasing Behavior"), |ui| {
        choose(
            ui,
            "parameter-erasing",
            &mut app.preferences.editor.parameter_erase,
            &[
                (EraseBehavior::SetToZero, "Set to Zero"),
                (EraseBehavior::RemovePoints, "Remove the Points"),
            ],
        );
    });
    toggle(
        ui,
        crate::i18n::t("Auto Insert Anchor Points"),
        &mut app.preferences.editor.auto_insert_anchor_points,
    );
    toggle(
        ui,
        crate::i18n::t("Sync Parameters with Note Movement"),
        &mut app.preferences.sync_note_parameters,
    );
    toggle(
        ui,
        crate::i18n::t("Hide Points in Freehand Mode"),
        &mut app.preferences.editor.hide_points_freehand,
    );
    toggle(
        ui,
        crate::i18n::t("Simplify Freehand-Drawn Curves"),
        &mut app.preferences.editor.simplify_freehand_curves,
    );
    toggle(
        ui,
        crate::i18n::t("Snap Points to Zero"),
        &mut app.preferences.editor.snap_points_to_zero,
    );
    toggle(
        ui,
        crate::i18n::t("Snap New Graph Points to the Grid"),
        &mut app.preferences.snap_graph_points,
    );
    toggle(
        ui,
        crate::i18n::t("Edit Point Coordinates on Hover"),
        &mut app.preferences.graph_coordinate_entry,
    );
    section(ui, crate::i18n::t("Automatic Processing"));
    toggle(
        ui,
        crate::i18n::t("Automatic Language Detection"),
        &mut app.preferences.editor.automatic_language_detection,
    );
    toggle(
        ui,
        crate::i18n::t("Automatically Detect Tempo After Importing Audio"),
        &mut app.preferences.auto_detect_tempo,
    );
    section(ui, crate::i18n::t("Decorations"));
    toggle(
        ui,
        crate::i18n::t("Show Character Image"),
        &mut app.preferences.display_background_image,
    );
    row(ui, crate::i18n::t("Image Transparency"), |ui| {
        let mut percent = app.preferences.background_transparency * 100.0;
        if crate::ui::slider::value(
            ui,
            "artwork-opacity",
            &mut percent,
            0.0,
            100.0,
            50.0,
            10.0,
            "%",
        )
        .changed()
        {
            app.preferences.background_transparency = percent / 100.0;
        }
    });
}
fn choose<T: PartialEq + Clone>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str)]) {
    let text = options
        .iter()
        .find(|(choice, _)| choice == value)
        .map_or("", |(_, label)| *label);
    crate::ui::theme::dropdown(id)
        .width(ui.available_width()).truncate()
            .selected_text(crate::i18n::t(text))
        .show_ui(ui, |ui| {
            for (choice, label) in options {
                ui.selectable_value(value, choice.clone(), crate::i18n::t(label));
            }
        });
}
