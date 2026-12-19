use crate::{app::App, ui::theme::*};
use eframe::egui::*;

const ERROR: Color32 = Color32::from_rgb(230, 139, 122);

/// Progress or outcome of the last install.
pub fn banner(app: &App, ui: &mut Ui) {
    let install = &app.library_install;
    if !install.busy() && install.results.is_empty() { return; }
    if install.busy() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(crate::i18n::t("Installing…")).color(TEXT()));
        });
    }
    for result in &install.results {
        match result {
            Ok(name) => ui.label(RichText::new(crate::lformat!("Installed {}", name)).color(GREEN)),
            Err(error) => ui.label(RichText::new(crate::i18n::message(error)).color(ERROR)),
        };
    }
    ui.add_space(16.0);
}
