mod format;
mod layout;

use super::controls::*;
use crate::{
    app::App,
    model::Extra,
    synthesis::runtime::{ExportRequest, export_directory},
    ui::{theme::*, track_color::TrackColors},
};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let mut config = app.editor.project.render_config.clone();
    let labels_only =
        config.get("labExport").and_then(serde_json::Value::as_str) == Some("labelsOnly");
    let mut tracks: Vec<_> = app
        .editor
        .project
        .tracks
        .iter()
        .map(|t| {
            (
                t.id,
                t.name.clone(),
                t.extra
                    .get("renderEnabled")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
                TrackColors::new(t).accent,
            )
        })
        .collect();
    let original_tracks = tracks.clone();
    let mut export_clicked = false;
    layout::padded(ui, |ui| {
        layout::label(ui, crate::i18n::t("Destination Folder"));
        let mut directory = string(&config, "destination");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let width = (ui.available_width() - 36.0).max(20.0);
            ui.add_sized(
                vec2(width, 28.0),
                TextEdit::singleline(&mut directory)
                    .vertical_align(Align::Center)
                    .margin(vec2(7.0, 5.0))
                    .background_color(BORDER()),
            );
            if folder_button(ui).clicked() {
                let mut picker =
                    rfd::FileDialog::new().set_title(crate::i18n::t("Select Export Folder"));
                if let Ok(path) = export_directory(&directory, app.path.as_deref()) {
                    picker = picker.set_directory(path);
                }
                if let Some(path) = picker.pick_folder() {
                    directory = path.display().to_string();
                }
            }
        });
        config.insert("destination".into(), directory.into());
        ui.add_space(20.0);
        layout::label(ui, crate::i18n::t("File Name"));
        let mut name = string(&config, "filename");
        field(ui, &mut name);
        config.insert("filename".into(), name.into());
        ui.add_space(20.0);
        ui.add_enabled_ui(!labels_only, |ui| {
            let mut bypass_levels = ["bypassGain", "bypassPan"]
                .iter()
                .any(|key| config.get(*key).and_then(serde_json::Value::as_bool) == Some(true));
            layout::checkbox(
                ui,
                &mut bypass_levels,
                crate::i18n::t("Bypass gain and panning"),
            );
            config.insert("bypassGain".into(), bypass_levels.into());
            config.insert("bypassPan".into(), bypass_levels.into());
            let mut bypass_effects = config
                .get("bypassEffects")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            layout::checkbox(ui, &mut bypass_effects, crate::i18n::t("Bypass effects"));
            config.insert("bypassEffects".into(), bypass_effects.into());
        });
        ui.add_space(8.0);
        let effects = config
            .get("bypassEffects")
            .and_then(serde_json::Value::as_bool)
            != Some(true);
        let ready = !app.editor.is_editing()
            && app
                .synthesis
                .export_ready(app.editor.revision, !labels_only, effects);
        export_clicked = ui
            .add_enabled(
                ready,
                Button::new((
                    Atom::grow(),
                    crate::i18n::t("Export to Files"),
                    Atom::grow(),
                ))
                .min_size(vec2(ui.available_width(), 28.0)),
            )
            .clicked();
        if app.synthesis.is_exporting() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::i18n::t("Exporting..."));
            });
        }
        if let Some(result) = &app.synthesis.export_result {
            match result {
                Ok(paths) => {
                    ui.label(crate::lformat!("Exported {} files", paths.len()))
                        .on_hover_text(
                            paths
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>()
                                .join("\n"),
                        );
                }
                Err(message) => error(ui, message),
            }
        }
    });
    layout::section(ui, crate::i18n::t("Tracks"), |ui| {
        let mut mix = config
            .get("exportMixDown")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        Frame::new()
            .fill(BACKGROUND())
            .inner_margin(4)
            .show(ui, |ui| {
                ui.set_min_height(190.0);
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 3.0;
                track_row(
                    ui,
                    &mut mix,
                    if labels_only {
                        crate::i18n::t("All vocal tracks")
                    } else {
                        crate::i18n::t("Export Mixdown")
                    },
                    TEXT(),
                );
                for (_, name, enabled, color) in &mut tracks {
                    track_row(ui, enabled, name, *color);
                }
            });
        config.insert("exportMixDown".into(), mix.into());
        pair(ui, |ui, width| {
            if ui
                .add_sized(vec2(width, 28.0), Button::new(crate::i18n::t("Select All")))
                .clicked()
            {
                config.insert("exportMixDown".into(), true.into());
                for (_, _, enabled, _) in &mut tracks {
                    *enabled = true;
                }
            }
            if ui
                .add_sized(
                    vec2(width, 28.0),
                    Button::new(crate::i18n::t("Unselect All")),
                )
                .clicked()
            {
                config.insert("exportMixDown".into(), false.into());
                for (_, _, enabled, _) in &mut tracks {
                    *enabled = false;
                }
            }
        });
    });
    layout::section(ui, crate::i18n::t("Format"), |ui| {
        format::show(ui, &mut config)
    });
    if config != app.editor.project.render_config || tracks != original_tracks {
        app.editor.begin(crate::i18n::t("Render Settings"));
        app.editor.project.render_config = config;
        for (id, _, enabled, _) in tracks {
            if let Some(track) = app.editor.project.tracks.iter_mut().find(|t| t.id == id) {
                track.extra.insert("renderEnabled".into(), enabled.into());
            }
        }
        app.editor.finish();
    }
    if export_clicked {
        start_export(app);
    }
    layout::section(ui, crate::i18n::t("Synthesis Status"), |ui| {
        super::super::synthesis::render_status(app, ui)
    });
}

fn start_export(app: &mut App) {
    let request = match ExportRequest::from_project(
        &app.editor.project,
        app.path.as_deref(),
        app.synthesis.library.settings.audio_converter.as_deref(),
    ) {
        Ok(request) => request,
        Err(message) => {
            app.synthesis.export_result = Some(Err(message));
            return;
        }
    };
    let existing: Vec<_> = request
        .paths()
        .filter(|path| path.exists())
        .map(|path| path.display().to_string())
        .collect();
    if !existing.is_empty()
        && rfd::MessageDialog::new()
            .set_title(crate::i18n::t("Overwrite Export Files"))
            .set_description(crate::lformat!(
                "These files already exist. Overwrite them?\n{}",
                existing.join("\n")
            ))
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            != rfd::MessageDialogResult::Yes
    {
        return;
    }
    app.synthesis.export_project(request, app.editor.revision);
}

fn string(config: &Extra, key: &str) -> String {
    config
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned()
}
fn numeric(ui: &mut Ui, config: &mut Extra, key: &str, label: &str, values: &[(u64, &str)]) {
    ui.weak(label);
    let mut value = config
        .get(key)
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(values[0].0);
    combo(ui, key, &mut value, values);
    config.insert(key.into(), value.into());
}
fn track_row(ui: &mut Ui, checked: &mut bool, name: &str, color: Color32) {
    let row = Frame::new()
        .fill(PANEL())
        .corner_radius(2)
        .inner_margin(Margin {
            left: 12,
            right: 6,
            top: 5,
            bottom: 5,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.checkbox(checked, name);
        });
    ui.painter().rect_filled(
        Rect::from_min_size(row.response.rect.min, vec2(3.0, row.response.rect.height())),
        0,
        color,
    );
}
fn folder_button(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
    ui.painter().rect(
        rect,
        3,
        if response.hovered() {
            BUTTON_HOVER()
        } else {
            BORDER()
        },
        Stroke::new(0.6, BUTTON()),
        StrokeKind::Inside,
    );
    let c = rect.center();
    let points = [
        (-5.5, -3.0),
        (-5.5, -5.0),
        (-1.0, -5.0),
        (1.0, -3.0),
        (5.5, -3.0),
        (5.5, 5.0),
        (-5.5, 5.0),
        (-5.5, -3.0),
    ];
    ui.painter().add(Shape::line(
        points.into_iter().map(|(x, y)| c + vec2(x, y)).collect(),
        Stroke::new(1.1, MUTED()),
    ));
    response.on_hover_text(crate::i18n::t("Select Destination Folder"))
}
