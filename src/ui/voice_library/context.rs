mod fields;

use super::{error_label, text, weak};
use crate::{
    app::App,
    synthesis::{
        runtime::{ContextImportPhase, ContextImportSource},
        voice::session_identity,
    },
};
use eframe::egui::*;

pub(super) fn controls(
    app: &mut App,
    ui: &mut Ui,
    selection: &crate::synthesis::settings::VoiceSelection,
) {
    if !app
        .synthesis
        .library
        .entry(selection)
        .and_then(|entry| entry.family)
        .is_some_and(|family| family.requires_identity())
    {
        return;
    }
    if let Some(result) = &app.synthesis.context_import.feedback {
        match result {
            Ok(message) => text(ui, message),
            Err(error) => error_label(ui, error),
        }
    }
    let label = if app.synthesis.needs_context_import(selection) {
        crate::i18n::t("Import Model Context...")
    } else {
        crate::i18n::t("Reimport Context...")
    };
    if ui
        .add_enabled(
            app.synthesis.can_import_context(selection),
            Button::new(label),
        )
        .on_hover_text(
            crate::i18n::t("Reimport this voice's model context from a local session, context file, manual identity, or original editor process"),
        )
        .on_disabled_hover_text(crate::i18n::t("This voice is unavailable, or voices are being scanned or imported"))
        .clicked()
    {
        app.synthesis.open_context_import(selection.clone());
    }
}

pub(super) fn dialog(app: &mut App, ctx: &Context) {
    let Some(dialog) = &mut app.synthesis.context_import.dialog else {
        return;
    };
    let mut refresh = false;
    let mut import = false;
    let mut cancel = false;
    let mut edited = false;
    let mut source = dialog.source;
    let importing = dialog.phase == ContextImportPhase::Importing;
    let modal = Modal::new(Id::new("voice-model-context-import")).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        text(ui, RichText::new(crate::i18n::t("Import Model Context")).strong().size(16.0));
        text(ui, crate::lformat!("Current voice: {}", dialog.voice_name));
        weak(
            ui,
            if dialog.model_version == 1 {
                crate::i18n::t("Version 1 compatible voices")
            } else {
                crate::i18n::t("Version 2 voices")
            },
        );
        ui.add_enabled_ui(!importing, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(session_identity::supports_session_import(), |ui| {
                    ui.selectable_value(
                        &mut source,
                        ContextImportSource::SessionFile,
                        crate::i18n::t("Local Session File"),
                    )
                    .on_disabled_hover_text(
                        crate::i18n::t("Importing a local session requires Windows x64. Import a context file or enter an identity on this platform."),
                    );
                });
                ui.add_enabled_ui(session_identity::supports_online_import(), |ui| {
                    ui.selectable_value(&mut source, ContextImportSource::Online, crate::i18n::t("Read from original editor"))
                        .on_disabled_hover_text(
                            crate::i18n::t("Reading from the original editor requires Windows x64. Import a context file or enter an identity on this platform."),
                        );
                });
            });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut source, ContextImportSource::File, crate::i18n::t("Context File"));
                ui.selectable_value(&mut source, ContextImportSource::Manual, crate::i18n::t("Manual Input"));
            });
        });
        ui.separator();
        ui.add_enabled_ui(!importing, |ui| {
            edited = fields::show(ui, dialog);
        });
        if edited {
            dialog.error = None;
        }
        if importing {
            ui.horizontal(|ui| {
                ui.spinner();
                text(ui, crate::i18n::t("Import"));
            });
        }
        if let Some(error) = &dialog.error {
            error_label(ui, error);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if dialog.source == ContextImportSource::Online {
                refresh = ui
                    .add_enabled(
                        dialog.phase == ContextImportPhase::Ready,
                        Button::new(crate::i18n::t("Refresh Processes")),
                    )
                    .clicked();
            }
            cancel = ui.add_enabled(!importing, Button::new(crate::i18n::t("CANCEL"))).clicked();
            import = ui
                .add_enabled(dialog.can_import(), Button::new(crate::i18n::t("Import")))
                .clicked();
        });
    });
    cancel |= !importing
        && modal.is_top_modal
        && !modal.any_popup_open
        && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    let source_changed = source != dialog.source;
    if edited {
        app.synthesis.clear_context_import_error();
    }
    if cancel {
        app.synthesis.cancel_context_import();
    } else if source_changed {
        app.synthesis.set_context_import_source(source);
    } else if import {
        app.synthesis.import_context();
    } else if refresh {
        app.synthesis.refresh_context_sources();
    }
}
