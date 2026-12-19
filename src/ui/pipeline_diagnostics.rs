use crate::app::App;
use eframe::egui::*;

pub(crate) fn show(app: &mut App, ui: &mut Ui) {
    let snapshot = app.synthesis.live_pipeline_snapshot();
    ui.strong(crate::i18n::t("Synthesis Status"));
    ui.label(crate::i18n::message(app.synthesis.status()));
    let stats = app.synthesis.stats;
    ui.label(crate::lformat!(
        "{} ready · {} running · {} queued · {} failed",
        stats.ready,
        stats.running,
        stats.queued,
        stats.failed
    ));
    ui.checkbox(
        &mut app.preferences.synthesis_logging,
        crate::i18n::t("Enable Synthesis Logging"),
    );
    app.synthesis
        .configure_pipeline_logging(app.preferences.synthesis_logging);
    ui.add(Label::new(crate::i18n::t("While enabled, records the full pipeline once per second to a JSONL log, including worker stages, unison members, cursor restarts, queues, caches, playback, and errors.")).wrap());
    if let Some(path) = app
        .synthesis
        .pipeline_diagnostics_path()
        .map(std::path::Path::to_path_buf)
    {
        ui.add(Label::new(path.display().to_string()).wrap());
        if ui.button(crate::i18n::t("Open Log Folder")).clicked()
            && let Some(parent) = path.parent()
            && let Err(error) = rynthvx::platform::open_in_file_manager(parent)
        {
            app.error = Some(error);
        }
    }
    if let Some(error) = app.synthesis.pipeline_diagnostics_error() {
        ui.colored_label(Color32::LIGHT_RED, error);
    }
    let dropped = app.synthesis.pipeline_log_dropped_records();
    if dropped > 0 {
        ui.colored_label(
            Color32::YELLOW,
            crate::lformat!(
                "{} log records skipped because disk writing could not keep up",
                dropped
            ),
        );
    }
    if !app.synthesis.pipeline_log_lines().is_empty() {
        ui.horizontal(|ui| {
            ui.label(crate::i18n::t(if app.preferences.synthesis_logging {
                "Live Log"
            } else {
                "Log (stopped)"
            }));
            if ui.button(crate::i18n::t("Copy Visible Log")).clicked() {
                ui.ctx().copy_text(
                    app.synthesis
                        .pipeline_log_lines()
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
        });
        ScrollArea::vertical()
            .id_salt("synthesis-live-log")
            .max_height(180.0)
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for line in app.synthesis.pipeline_log_lines() {
                    ui.add(Label::new(RichText::new(line).monospace().size(11.0)).wrap());
                }
            });
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(crate::i18n::t("Copy Pipeline Snapshot"))
            .clicked()
        {
            match serde_json::to_string_pretty(snapshot.as_ref()) {
                Ok(text) => ui.ctx().copy_text(text),
                Err(error) => app.error = Some(error.to_string()),
            }
        }
        if ui
            .button(crate::i18n::t("Save Pipeline Snapshot..."))
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name("synthesis-pipeline.json")
                .add_filter("JSON", &["json"])
                .save_file()
        {
            let result = serde_json::to_vec_pretty(snapshot.as_ref())
                .map_err(|error| error.to_string())
                .and_then(|bytes| rynthvx::storage::atomic_write(&path, &bytes));
            if let Err(error) = result {
                app.error = Some(error);
            }
        }
    });
    if let Some(voices) = snapshot["voices"].as_array() {
        for voice in voices {
            let name = voice["name"].as_str().unwrap_or("Voice");
            let worker = &voice["worker"];
            ui.label(format!(
                "{name} · {} · {:.1}s",
                worker["phase"].as_str().unwrap_or("No worker"),
                worker["phase_seconds"].as_f64().unwrap_or(0.0)
            ));
            if let Some(groups) = worker["groups"].as_array() {
                for group in groups.iter().filter(|group| {
                    matches!(
                        group["detail"]["state"].as_str(),
                        Some("preparing" | "rendering" | "failed")
                    )
                }) {
                    let detail = &group["detail"];
                    ui.collapsing(
                        format!(
                            "{} · {}",
                            group["owner"],
                            detail["state"].as_str().unwrap_or("")
                        ),
                        |ui| {
                            if let Ok(text) = serde_json::to_string_pretty(detail) {
                                ui.add(
                                    Label::new(RichText::new(text).monospace().size(11.0)).wrap(),
                                );
                            }
                        },
                    );
                }
            }
        }
    }
    ui.collapsing(crate::i18n::t("Full Pipeline Snapshot"), |ui| {
        if let Ok(text) = serde_json::to_string_pretty(snapshot.as_ref()) {
            ui.add(Label::new(RichText::new(text).monospace().size(11.0)).wrap());
        }
    });
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs(1));
}
