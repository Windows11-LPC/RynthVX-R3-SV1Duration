use super::widgets::*;
use crate::{app::App, ui::state::Column};
use eframe::egui::*;

pub(super) fn general(app: &mut App, ui: &mut Ui) {
    language_row(app, ui);
    default_track_row(app, ui);
    scaling_row(app, ui);
    super::graphics::show(app, ui);
    section(ui, crate::i18n::t("Help and Guidance"));
    toggle(ui, crate::i18n::t("Show Status Bar"), &mut app.preferences.show_status_bar);
    toggle(ui, crate::i18n::t("Show Control Hints"), &mut app.preferences.control_hints);
    toggle(ui, crate::i18n::t("Show Contextual Tooltips"), &mut app.preferences.contextual_tooltips);
    super::executables::rocoflex(app, ui);
}

pub(crate) fn language_row(app: &mut App, ui: &mut Ui) {
    row(ui, crate::i18n::t("Interface Language"), |ui| {
        crate::ui::theme::dropdown("interface-language").width(ui.available_width()).truncate()
            .selected_text(app.preferences.language.name()).show_ui(ui,|ui| {
                for language in crate::i18n::Language::ALL {
                    if ui.selectable_value(&mut app.preferences.language,language,language.name()).changed() {
                        crate::i18n::set_language(language);
                    }
                }
            });
    });
}

pub(crate) fn default_track_row(app: &mut App, ui: &mut Ui) {
    row(ui, crate::i18n::t("Default Initial Track"), |ui| {
        crate::ui::theme::dropdown("default-initial-track")
            .width(ui.available_width()).truncate()
            .selected_text(crate::i18n::t(if app.preferences.default_instrument_track { "Instrument Track" } else { "Voice Track" }))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.preferences.default_instrument_track, false, crate::i18n::t("Voice Track"));
                ui.selectable_value(&mut app.preferences.default_instrument_track, true, crate::i18n::t("Instrument Track"));
            });
    });
}

pub(crate) fn scaling_row(app: &mut App, ui: &mut Ui) {
    row(ui, crate::i18n::t("Interface Scaling"), |ui| {
        let scale = crate::ui::slider::Slider::new(
            ui.make_persistent_id("zoom"), "", f64::from(app.preferences.zoom * 100.0),
            25.0, 200.0, 100.0,
        )
        .step(5.0)
        .suffix("%")
        .show(ui);
        if let Some(change) = scale.change {
            app.preferences.zoom = (change.value / 100.0) as f32;
        }
    });
}

pub(super) fn editing(app: &mut App, ui: &mut Ui) {
    super::editor::show(app, ui);
}

pub(super) fn rendering(app: &mut App, ui: &mut Ui) {
    use crate::synthesis::disk_cache::{self, MAX_CACHE_GB_SLIDER, MAX_RENDER_THREADS, RenderCacheLevel};
    use std::time::{Duration, Instant};

    toggle_hint(
        ui,
        crate::i18n::t("Show Animated Rendering Status"),
        Some(crate::i18n::t(
            "Visualize the current rendering status by displaying an indicator and the progress on note groups and time axis.",
        )),
        &mut app.preferences.show_rendering_animation,
    );
    row_with_hint(
        ui,
        crate::i18n::t("Number of Threads Used for Rendering"),
        Some(crate::i18n::t("Set the number of CPU threads used for rendering.")),
        |ui| {
            let mut value = app.preferences.render_threads as f64;
            let output = crate::ui::slider::Slider::new(
                ui.make_persistent_id("render-threads"),
                "",
                value,
                0.0,
                MAX_RENDER_THREADS as f64,
                0.0,
            )
            .step(1.0)
            .numeric(true)
            .live()
            .format(&|v| {
                let rounded = v.round() as usize;
                if rounded == 0 {
                    crate::i18n::t("Auto").into()
                } else {
                    rounded.to_string()
                }
            })
            .show(ui);
            if let Some(change) = output.change {
                value = change.value.round().clamp(0.0, MAX_RENDER_THREADS as f64);
                app.preferences.render_threads = value as usize;
            }
            Some(output.response)
        },
    );

    section(ui, crate::i18n::t("Render Cache"));
    commentary(
        ui,
        crate::i18n::t(
            "Render Cache stores synthesized phoneme, pitch and audio data on the disk to speed up re-opening projects and reduce memory usage. The cache for all projects are stored in a central location and can grow over time.",
        ),
    );

    let size_id = Id::new("settings-render-cache-size");
    let now = Instant::now();
    let size_bytes = ui
        .ctx()
        .data(|data| data.get_temp::<(u64, Instant)>(size_id))
        .filter(|(_, sampled_at)| now.duration_since(*sampled_at) < Duration::from_secs(1))
        .map(|(bytes, _)| bytes)
        .unwrap_or_else(|| {
            let bytes = app.synthesis.render_cache_size_bytes();
            ui.ctx().data_mut(|data| data.insert_temp(size_id, (bytes, now)));
            bytes
        });

    row(
        ui,
        &format!("{}: {}", crate::i18n::t("Current Cache Size"), format_cache_size(size_bytes)),
        |ui| {
            if ui.button(crate::i18n::t("Clear Render Cache")).clicked() {
                app.confirm_clear_cache = true;
                ui.ctx().data_mut(|data| data.remove::<(u64, Instant)>(size_id));
            }
        },
    );
    let location_label = disk_cache::root_dir()
        .map(|root| format!("{}: {}", crate::i18n::t("Cache Location"), root.display()))
        .unwrap_or_else(|| crate::i18n::t("Cache Location").to_owned());
    row(ui, &location_label, |ui| {
        if ui.button(crate::i18n::t("Change Cache Location…")).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title(crate::i18n::t("Change Cache Location…"))
                .pick_folder()
        {
            app.preferences.render_cache_location = Some(path);
            ui.ctx().data_mut(|data| data.remove::<(u64, Instant)>(size_id));
        }
        if app.preferences.render_cache_location.is_some()
            && ui.button(crate::i18n::t("Reset")).clicked()
        {
            app.preferences.render_cache_location = None;
            ui.ctx().data_mut(|data| data.remove::<(u64, Instant)>(size_id));
        }
    });

    row(ui, crate::i18n::t("Maximum Cache Size"), |ui| {
        let mut value = app.preferences.render_cache_max_gb as f64;
        let output = crate::ui::slider::Slider::new(
            ui.make_persistent_id("render-cache-max-gb"),
            "",
            value,
            0.0,
            MAX_CACHE_GB_SLIDER as f64,
            disk_cache::DEFAULT_CACHE_MAX_GB as f64,
        )
        .step(1.0)
        .numeric(true)
        .live()
        .format(&|v| {
            let gb = v.round() as usize;
            if gb == 0 {
                crate::i18n::t("Unlimited").into()
            } else {
                format!("{gb} GB")
            }
        })
        .show(ui);
        if let Some(change) = output.change {
            value = change.value.round().clamp(0.0, MAX_CACHE_GB_SLIDER as f64);
            app.preferences.render_cache_max_gb = value as usize;
        }
    });
    description(
        ui,
        crate::i18n::t(
            "Caches of projects that are not currently open are deleted at startup, least recently used first, until the total is within this limit.",
        ),
    );

    let width = option_width(ui, RenderCacheLevel::ALL.map(|level| level.label()));
    row_sized(ui, crate::i18n::t("Render Cache Level"), None, width, |ui| {
        Some(crate::ui::theme::dropdown("render-cache-level")
            .width(ui.available_width()).truncate()
            .selected_text(app.preferences.render_cache_level.label())
            .show_ui(ui, |ui| {
                for level in RenderCacheLevel::ALL {
                    ui.selectable_value(&mut app.preferences.render_cache_level, level, level.label());
                }
            }).response)
    });

    section(ui, crate::i18n::t("Live Preview"));
    commentary(
        ui,
        crate::i18n::t(
            "Live Preview is for continuously re-rendering and visualizing the pitch when you modify a parameter or control point by dragging or freehand drawing. While offering quick visual feedback, it may cause performance issues when the area being modified is large. The following settings control the threshold for Live Preview to be enabled.",
        ),
    );
    row(ui, crate::i18n::t("Max Number of Notes to Trigger Re-render"), |ui| {
        let mut notes = app.preferences.live_preview_max_notes;
        if crate::ui::slider::value(ui, "live-preview-max-notes", &mut notes, 1., 16., 8, 1., "").changed() {
            app.preferences.live_preview_max_notes = notes.clamp(1, 16);
        }
    });
    row(ui, crate::i18n::t("Max Number of Quarters to Trigger Re-render"), |ui| {
        let mut quarters = app.preferences.live_preview_max_quarters;
        if crate::ui::slider::value(ui, "live-preview-max-quarters", &mut quarters, 1., 16., 8, 1., "").changed() {
            app.preferences.live_preview_max_quarters = quarters.clamp(1, 16);
        }
    });

    section(ui, crate::i18n::t("Audio Export"));
    super::executables::audio_converter(app, ui);
    row(ui, crate::i18n::t("Export Settings"), |ui| {
        if ui.button(crate::i18n::t("Open Render Panel")).clicked() {
            if !app.view.columns.contains(&Column::Render) {
                app.view.toggle(Column::Render);
            }
            app.settings = false;
        }
    });
}

fn format_cache_size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * MB;
    if bytes as f64 >= GB {
        format!("{:.2} GB", bytes as f64 / GB)
    } else {
        format!("{:.2} MB", bytes as f64 / MB)
    }
}
