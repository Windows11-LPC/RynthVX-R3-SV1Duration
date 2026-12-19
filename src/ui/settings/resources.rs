mod advanced;
mod instruments;
mod layout;
mod models;
mod phoneme;
mod voices;

use crate::app::App;
use eframe::egui::*;
use std::path::{Path, PathBuf};

pub(super) fn title_actions(app: &mut App, ui: &mut Ui, available: Rect) {
    if !available.is_positive() {
        return;
    }
    let label = crate::i18n::t("Open Product Manager ↗");
    let text_width = ui
        .painter()
        .layout_no_wrap(
            label.to_owned(),
            TextStyle::Button.resolve(ui.style()),
            ui.visuals().text_color(),
        )
        .size()
        .x;
    let width = (text_width + 2.0 * ui.spacing().button_padding.x).min(available.width());
    let rect = Rect::from_center_size(
        pos2(available.right() - width * 0.5, available.center().y),
        vec2(width, 28.0),
    );
    if ui.put(rect, Button::new(label).truncate()).clicked() {
        app.voice_manager = true;
        app.settings = false;
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    voices::show(app, ui);
    phoneme::show(app, ui);
    instruments::show(app, ui);
    models::show(app, ui);
    advanced::show(app, ui);
}

fn reveal(app: &mut App, path: &Path) {
    if let Err(error) = rynthvx::platform::open_in_file_manager(path) {
        app.error = Some(error);
    }
}

fn pick_folder(start: Option<&Path>) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new();
    match start {
        Some(path) => dialog.set_directory(path),
        None => dialog,
    }
    .pick_folder()
}
