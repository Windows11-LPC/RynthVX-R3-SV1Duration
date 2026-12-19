mod cards;
mod catalog;
mod details;
mod feedback;
mod toolbar;
mod filters;

use super::{error_label, paths, text};
use crate::{app::App, ui::theme::*};
use eframe::egui::*;
use std::{collections::BTreeMap, path::PathBuf};

use crate::ui::resource_manager::{ACCENT, CARD, INK, Sort};
#[derive(Clone, Default)]
struct State {
    query: String,
    sort: Sort,
    filters: filters::Filters,
    filter_open: bool,
    versions: BTreeMap<crate::synthesis::voice::VoiceProductKey, crate::synthesis::settings::VoiceSelection>,
    expanded: Option<String>,
    root: Option<PathBuf>,
    sv1_root: Option<PathBuf>,
}

pub fn content(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let id = Id::new("voice-manager-state");
    let mut state = ctx
        .data_mut(|data| data.get_temp::<State>(id))
        .unwrap_or_default();
    if state.root != app.synthesis.library.settings.databases
        || state.sv1_root != app.synthesis.library.settings.sv1_databases
    {
        state = State {
            root: app.synthesis.library.settings.databases.clone(),
            sv1_root: app.synthesis.library.settings.sv1_databases.clone(),
            ..Default::default()
        };
    }
    show(app, ui, &mut state);
    ctx.data_mut(|data| data.insert_temp(id, state));
}

fn show(app: &mut App, ui: &mut Ui, state: &mut State) {
    toolbar::show(app, ui, state);
    ui.add_space(28.0);
    crate::ui::library_install::banner(app, ui);
    let entries = catalog::entries(app, state);
    if app.synthesis.library.is_scanning() {
        ui.horizontal(|ui| {
            ui.spinner();
            text(ui, crate::i18n::t("Scanning voices..."));
        });
        return;
    }
    if let Some(error) = app.synthesis.library.settings_error() {
        error_label(ui, crate::i18n::t("Could not read voice list"));
        ui.collapsing(crate::i18n::t("Show Cause"), |ui| error_label(ui, error));
        ui.menu_button(crate::i18n::t("Select Voice Directory..."), |ui| {
            paths::directory_menu(app, ui)
        });
        return;
    }
    if let Some(error) = app.synthesis.library.catalog_error() {
        error_label(
            ui,
            if app
                .synthesis
                .library
                .catalog()
                .is_some_and(|catalog| !catalog.entries.is_empty())
            {
                crate::i18n::t("Some voice directories could not be read")
            } else {
                crate::i18n::t("Could not read voice directory")
            },
        );
        ui.collapsing(crate::i18n::t("Show Cause"), |ui| error_label(ui, error));
        ui.menu_button(crate::i18n::t("Select Voice Directory..."), |ui| {
            paths::directory_menu(app, ui)
        });
        ui.add_space(12.0);
    }
    feedback::scan_notices(app, ui);
    if entries.is_empty() {
        empty(app, ui, state);
    } else {
        ui.spacing_mut().item_spacing.y = 16.0;
        for entry in &entries {
            cards::show(app, ui, entry, state);
        }
    }
}

fn empty(app: &mut App, ui: &mut Ui, state: &mut State) {
    Frame::new()
        .fill(CARD)
        .corner_radius(13)
        .inner_margin(28)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(100.0);
            if !state.query.is_empty() || state.filters.count() > 0 {
                text(
                    ui,
                    RichText::new(crate::i18n::t("No matching voices"))
                        .font(section_title_font())
                        .size(16.0),
                );
                if ui.button(crate::i18n::t("Clear Search and Filters")).clicked() {
                    state.query.clear();
                    state.filters = filters::Filters::default();
                }
            } else {
                text(
                    ui,
                    RichText::new(crate::i18n::t("No voices to display"))
                        .font(section_title_font())
                        .size(16.0),
                );
                ui.menu_button(crate::i18n::t("Select Voice Directory..."), |ui| {
                    paths::directory_menu(app, ui)
                });
            }
        });
}
