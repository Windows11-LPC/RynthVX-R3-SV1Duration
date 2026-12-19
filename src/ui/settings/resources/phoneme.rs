use super::layout::{FolderRow, RowAction, folder_row, section, text_button};
use crate::{app::App, i18n::t, synthesis::settings::DetectedPhonemeData};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let mut add = false;
    let open = section(ui, "phoneme-data", t("Phoneme Data"), true, |ui| {
        add = text_button(ui, t("+ Add Folder"), true);
    });
    let mut sources = app.synthesis.library.settings.phoneme_sources.clone();
    let mut changed = false;
    if add && let Some(path) = super::pick_folder(None) {
        sources.push(path);
        changed = true;
    }
    if open {
        let mut remove = None;
        for (index, source) in sources.iter_mut().enumerate() {
            let chips: Vec<&'static str> = DetectedPhonemeData::detect(source.as_path())
                .into_iter()
                .map(DetectedPhonemeData::label)
                .collect();
            let row = FolderRow {
                chips: &chips,
                warning: chips.is_empty().then_some("No phoneme data found"),
                ..FolderRow::new(source.as_path())
            };
            match folder_row(ui, row) {
                Some(RowAction::Show) => super::reveal(app, source.as_path()),
                Some(RowAction::Change) => {
                    if let Some(path) = super::pick_folder(Some(source.as_path())) {
                        *source = path;
                        changed = true;
                    }
                }
                Some(RowAction::Remove) => remove = Some(index),
                None => {}
            }
        }
        if let Some(index) = remove {
            sources.remove(index);
            changed = true;
        }
    }
    if changed {
        app.synthesis.set_phoneme_sources(sources);
    }
}
