use super::{text, weak};
use crate::synthesis::runtime::{ContextImportDialog, ContextImportPhase, ContextImportSource};
use eframe::egui::*;
use zeroize::Zeroize;

pub(super) fn show(ui: &mut Ui, dialog: &mut ContextImportDialog) -> bool {
    match dialog.source {
        ContextImportSource::SessionFile => session_file(ui, dialog),
        ContextImportSource::File => file(ui, dialog),
        ContextImportSource::Manual => manual(ui, dialog),
        ContextImportSource::Online => online(ui, dialog),
    }
}

fn session_file(ui: &mut Ui, dialog: &mut ContextImportDialog) -> bool {
    text(
        ui,
        crate::i18n::t("Load a session."),
    );
    if let Some(path) = &dialog.session_path {
        super::super::paths::path_label(ui,Some(path));
    } else {
        weak(ui, crate::i18n::t("No session selected"));
    }
    let mut changed = false;
    if ui.button(crate::i18n::t("Load session...")).clicked() {
        let mut picker = rfd::FileDialog::new().set_title(crate::i18n::t("Load session"));
        if let Some(parent) = dialog.session_path.as_ref().and_then(|path| path.parent()) {
            picker = picker.set_directory(parent);
        }
        if let Some(path) = picker.pick_file() {
            dialog.session_path = Some(path);
            dialog.session_key.zeroize();
            dialog.session_key_required = false;
            changed = true;
        }
    }
    if dialog.session_key_required {
        text(ui, crate::i18n::t("Automatic session decryption failed. Enter the session decryption key to retry."));
        changed |= ui.add(TextEdit::singleline(&mut dialog.session_key)
            .password(true).hint_text(crate::i18n::t("Decimal integer or 0x-prefixed hexadecimal"))
            .desired_width(f32::INFINITY)).changed();
    }
    changed
}

fn file(ui: &mut Ui, dialog: &mut ContextImportDialog) -> bool {
    if let Some(path) = &dialog.file_path {
        super::super::paths::path_label(ui,Some(path));
    } else {
        weak(ui, crate::i18n::t("No file selected"));
    }
    if !ui.button(crate::i18n::t("Select Context File...")).clicked() {
        return false;
    }
    let mut picker = rfd::FileDialog::new()
        .set_title(crate::i18n::t("Select Model Context File"))
        .add_filter(crate::i18n::t("Model Context JSON"), &["json"]);
    if let Some(parent) = dialog.file_path.as_ref().and_then(|path| path.parent()) {
        picker = picker.set_directory(parent);
    }
    if let Some(path) = picker.pick_file() {
        dialog.file_path = Some(path);
        return true;
    }
    false
}

fn manual(ui: &mut Ui, dialog: &mut ContextImportDialog) -> bool {
    ui.add(
        TextEdit::singleline(&mut dialog.manual_identity)
            .desired_width(f32::INFINITY)
            .hint_text(crate::i18n::t("Decimal integer or 0x-prefixed hexadecimal"))
            .password(true),
    )
    .changed()
}

fn online(ui: &mut Ui, dialog: &mut ContextImportDialog) -> bool {
    if dialog.phase == ContextImportPhase::Discovering {
        ui.horizontal(|ui| {
            ui.spinner();
            text(ui, crate::i18n::t("Finding open editors..."));
        });
        return false;
    }
    if dialog.sources.is_empty() {
        weak(ui, crate::i18n::t("No supported editor process found. Open the original editor, then refresh."));
        return false;
    }
    let mut changed = false;
    ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
        for source in &dialog.sources {
            changed |= ui
                .radio_value(
                    &mut dialog.selected_process,
                    Some(source.process_id),
                    format!("{} · PID {}", source.label, source.process_id),
                )
                .changed();
        }
    });
    changed
}
