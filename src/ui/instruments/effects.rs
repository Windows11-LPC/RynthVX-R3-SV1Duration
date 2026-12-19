mod controls;
mod graphs;
use controls::{knobs, number, scale, section};
mod edit;
pub(crate) use edit::finish_frame;
pub(crate) mod room;
use crate::{app::App, synthesis::effects::Configuration};
use eframe::egui::*;
use serde_json::{Value, json};

fn editable(source: &Value, defaults: &Value) -> Result<Value, String> {
    let object = source
        .as_object()
        .ok_or("Effect settings must be an object")?;
    let mut result = source.clone();
    for (key, default) in defaults.as_object().unwrap() {
        let Some(value) = object.get(key) else {
            result[key] = default.clone();
            continue;
        };
        let fields = value
            .as_object()
            .ok_or_else(|| format!("Invalid effect settings: {key}"))?;
        for (name, default) in default.as_object().unwrap() {
            if !fields.contains_key(name) {
                result[key][name] = default.clone();
            }
        }
    }
    let eq = &result["postRoomEq"];
    if !eq["lowShelf"].is_object()
        || !eq["filters"]
            .as_array()
            .is_some_and(|v| v.len() == 3 && v.iter().all(Value::is_object))
    {
        return Err("Equalizer requires three filters and a low shelf".into());
    }
    Ok(result)
}
pub fn show(app: &mut App, ui: &mut Ui) {
    let mut defaults = Configuration::defaults();
    if !app.editor.current_track().is_instrument() {
        defaults["room"] = json!({"enabled":false,"positionX":0.0,"positionY":0.0,"size":15.0,"reflectionGain":0.0});
    }
    let source = app
        .editor
        .current_track()
        .mixer
        .get("fxParams")
        .cloned()
        .unwrap_or_else(|| defaults.clone());
    let mut value = match editable(&source, &defaults) {
        Ok(v) => v,
        Err(error) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
            return;
        }
    };
    let mut initial = value.clone();
    let was_linked = room::linked(&app.editor.project);
    let mut linked = was_linked;
    let owned = edit::owns(app, ui.ctx());
    if owned {
        edit::begin(app, ui.ctx());
    }
    let can_edit = !app.editor.is_editing() || owned;
    let analysis = app.synthesis.effect_analysis(app.editor.track);
    let compressor_history = app.synthesis.effect_compressor_history(app.editor.track);
    let seconds = app.synthesis.playback_clock(true);
    ui.add_enabled_ui(can_edit, |ui| {
        ui.push_id(("track-effects", app.editor.track), |ui| {
            Frame::new().inner_margin(16).show(ui, |ui| {
                ui.label(crate::i18n::t("Preset"));
                if crate::ui::presets::show(app, ui, crate::ui::presets::Kind::Effects) {
                    value = app
                        .editor
                        .current_track()
                        .mixer
                        .get("fxParams")
                        .cloned()
                        .unwrap_or_else(|| defaults.clone());
                    initial = value.clone();
                }
            });
            if !app.editor.current_track().is_instrument() {
                section(ui, "room", "Room Sound", &mut value["room"], |ui, v| {
                    room::show(app, ui, v, &mut linked)
                });
            }
            section(ui, "eq", "Equalizer", &mut value["postRoomEq"], |ui, v| {
                let graph = graphs::Equalizer::interact(ui, v, app.preferences.graph_coordinate_entry);
                let selected = graph.selected;
                ui.push_id(selected, |ui| {
                    let p = if selected == 0 {
                        &mut v["lowShelf"]
                    } else {
                        &mut v["filters"][selected - 1]
                    };
                    knobs(
                        ui,
                        p,
                        &[
                            (
                                "freq",
                                "Freq.",
                                scale(
                                    24.,
                                    19000.,
                                    if selected == 0 {
                                        25.
                                    } else {
                                        [117.7, 692.8, 4077.7][selected - 1]
                                    },
                                    0.1,
                                    true,
                                    " Hz",
                                ),
                            ),
                            (
                                "gain",
                                "Effects_Gain",
                                scale(-24., 24., 0., 0.1, false, " dB"),
                            ),
                            ("q", "Q", scale(0.1, 18., 0.71, 0.01, false, "").skewed(0.2)),
                        ],
                        (selected == 0).then_some("q"),
                    );
                });
                let live = seconds.and_then(|_| app.synthesis.effect_spectrum(app.editor.track));
                let spectrum = live.as_deref().or_else(|| analysis.last()
                    .filter(|(time, _)| seconds.is_some_and(|seconds| seconds - time < 0.15))
                    .map(|(_, sample)| sample.spectrum.as_ref()));
                graph.paint(ui, v, spectrum);

            });
            section(
                ui,
                "compressor",
                "Compressor",
                &mut value["compressor"],
                |ui, v| {
                    let graph = graphs::Compressor::interact(ui, v);
                    knobs(
                        ui,
                        v,
                        &[
                            (
                                "threshold",
                                "Thresh.",
                                scale(-70., 12., -10., 0.1, false, " dB"),
                            ),
                            (
                                "attack",
                                "Attack",
                                scale(0., 0.5, 0., 0.001, false, " s")
                                    .skewed(0.5)
                                    .display_as(1000.0, " ms"),
                            ),
                            (
                                "ratio",
                                "Ratio",
                                scale(1., 40., 4., 0.1, false, ":1").skewed(0.2),
                            ),
                        ],
                        None,
                    );
                    graph.paint(ui, v, &compressor_history, seconds);
                },
            );
            section(ui, "reverb", "Reverb", &mut value["reverb"], |ui, v| {
                let original = v
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("clean")
                    .to_owned();
                let mut selected = original.clone();
                crate::ui::theme::dropdown("type")
                    .width(ui.available_width())
                    .selected_text(super::native_label(match selected.as_str() {
                        "hall" => "Reverb_Hall",
                        "room" => "Reverb_Room",
                        _ => "Reverb_Clean",
                    }))
                    .show_ui(ui, |ui| {
                        for (key, label) in [
                            ("clean", "Reverb_Clean"),
                            ("hall", "Reverb_Hall"),
                            ("room", "Reverb_Room"),
                        ] {
                            ui.selectable_value(
                                &mut selected,
                                key.to_owned(),
                                super::native_label(label),
                            );
                        }
                    });
                if selected != original {
                    v["type"] = json!(selected);
                }
                knobs(
                    ui,
                    v,
                    &[
                        (
                            "preDelay",
                            "Pre-Delay",
                            scale(0., 0.2, 0.05, 0.001, false, " s")
                                .skewed(0.5)
                                .display_as(1000.0, " ms"),
                        ),
                        (
                            "decay",
                            "Decay",
                            scale(0.1, 10., 1., 0.01, false, " s").skewed(0.5),
                        ),
                        (
                            "dryWetRatio",
                            "Dry/Wet",
                            scale(0., 1., 0.5, 0.01, false, "").display_as(100.0, "%"),
                        ),
                    ],
                    None,
                );
            });
        });
    });
    if (value != initial || was_linked != linked) && can_edit {
        edit::begin(app, ui.ctx());
        room::apply_link(
            &mut app.editor.project,
            app.editor.track,
            &initial["room"],
            &value["room"],
            was_linked,
            linked,
        );
        let track = app
            .editor
            .project
            .tracks
            .iter_mut()
            .find(|t| t.id == app.editor.track)
            .unwrap();
        track.mixer.insert("fxParams".into(), value);
        ui.ctx().request_repaint();
    }
    if seconds.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
}
