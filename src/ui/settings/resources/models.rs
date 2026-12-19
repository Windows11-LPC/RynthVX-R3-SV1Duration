use super::layout::{FolderRow, RowAction, folder_row, section, text_button};
use crate::{app::App, i18n::t};
use eframe::egui::*;
use std::path::{Path, PathBuf};

/// RNNI pronunciation model files and folders.
pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let scanning = app.synthesis.library.scanning_dictionaries();
    let (mut add_file, mut add_folder, mut rescan) = (false, false, false);
    let open = section(ui, "pronunciation-models", t("Pronunciation Models"), true, |ui| {
        rescan = text_button(ui, t("Rescan"), !scanning);
        add_folder = text_button(ui, t("+ Add Folder"), true);
        add_file = text_button(ui, t("+ Add File"), true);
    });
    let mut change: Option<(Option<PathBuf>, Option<PathBuf>)> = None;
    if add_file && let Some(path) = choose(false, None) {
        change = Some((None, Some(path)));
    }
    if add_folder && let Some(path) = super::pick_folder(None) {
        change = Some((None, Some(path)));
    }
    if rescan {
        app.synthesis.rescan_dictionaries();
    }
    if open {
        match app.synthesis.library.dictionary_sources.clone() {
            Ok(sources) => {
                for source in &sources {
                    match folder_row(ui, FolderRow::new(source)) {
                        Some(RowAction::Show) => super::reveal(app, source),
                        Some(RowAction::Change) => {
                            if let Some(path) = choose(!is_model_file(source), Some(source)) {
                                change = Some((Some(source.clone()), Some(path)));
                            }
                        }
                        Some(RowAction::Remove) => change = Some((Some(source.clone()), None)),
                        None => {}
                    }
                }
            }
            Err(error) => crate::ui::resource_manager::error_label(ui, crate::i18n::message(&error)),
        }
        if scanning {
            ui.spinner();
        }
        let errors: Vec<String> = app.synthesis.library.dictionary_errors().map(crate::i18n::message).collect();
        for error in errors {
            crate::ui::resource_manager::error_label(ui, error);
        }
        models(app, ui);
    }
    if let Some((remove, add)) = change
        && let Err(error) = app.synthesis.set_dictionary_source(remove.as_deref(), add.as_deref())
    {
        app.error = Some(error);
    }
}

fn models(app: &App, ui: &mut Ui) {
    for model in app.synthesis.library.dictionary_models() {
        ui.push_id(&model.id, |ui| {
            CollapsingHeader::new(model.label()).show(ui, |ui| {
                ui.add(Label::new(RichText::new(model.path.display().to_string()).small().weak()).truncate());
                let languages: Vec<_> = model.required_languages().map(|language| t(language.label())).collect();
                ui.weak(format!("{} · {}", t("Required voice languages"), languages.join(" · ")));
            });
        });
    }
}

fn is_model_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("rnni"))
}

fn choose(folder: bool, current: Option<&Path>) -> Option<PathBuf> {
    if folder {
        return super::pick_folder(current);
    }
    let mut dialog = rfd::FileDialog::new().add_filter("RNNI", &["rnni"]);
    if let Some(parent) = current.and_then(Path::parent) {
        dialog = dialog.set_directory(parent);
    }
    dialog.pick_file()
}
