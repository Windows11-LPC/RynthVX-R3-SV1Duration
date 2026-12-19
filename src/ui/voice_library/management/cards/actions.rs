use super::super::{super::paths, State, catalog};
use crate::{
    app::App,
    synthesis::{runtime::VoiceState, voice::VoiceCatalogEntry},
};
use eframe::egui::*;

pub(super) fn primary(
    app: &mut App,
    ui: &mut Ui,
    entry: &VoiceCatalogEntry,
    state: &mut State,
    current: bool,
    stable: bool,
) {
    let key = entry.selection();
    let voice = app.synthesis.voice_state(&key);
    let loading = matches!(voice, VoiceState::Loading);
    let problem =
        matches!(voice, VoiceState::Loaded(_)) && app.synthesis.voice_error(&key).is_some();
    let loaded = matches!(voice, VoiceState::Loaded(_)) && !problem;
    let missing_dictionary = app
        .synthesis
        .library
        .settings
        .phoneme_directory(entry)
        .is_none();
    let label = crate::i18n::t("Load Voice");
    let enabled = stable
        && entry.availability.is_loadable()
        && !(current && loading)
        && !(current && loaded)
        && !app.editor.current_track().is_instrumental()
        && !app.editor.current_track().is_instrument()
        && !app.synthesis.library.is_scanning()
        && app.synthesis.library.settings_error().is_none();
    let outline = loaded || problem || missing_dictionary;
    let size = vec2(ui.available_width(), 36.0);
    if crate::ui::resource_manager::action_button(ui, label, size, enabled, outline).clicked() {
        if problem {
            state.expanded = Some(entry.database_id.clone());
        } else if missing_dictionary {
            if let Some(version) = crate::synthesis::settings::PhonemeVersion::entry(entry) {
                paths::choose_phoneme_data(app, version);
            }
        } else if current {
            app.reload_voice();
        } else {
            app.select_voice(catalog::selection(entry));
        }
    }
}

pub(super) fn menu(
    app: &mut App,
    ui: &mut Ui,
    entry: &VoiceCatalogEntry,
    state: &mut State,
    current: bool,
) {
    crate::ui::resource_manager::more(ui, crate::i18n::t("More Voice Actions"), |ui| {
        crate::ui::resource_manager::details_action(ui, &mut state.expanded, &entry.database_id);
        if !matches!(
            app.synthesis.voice_state(&entry.selection()),
            VoiceState::Unloaded
        ) {
            if ui
                .add_enabled(
                    !matches!(
                        app.synthesis.voice_state(&entry.selection()),
                        VoiceState::Loading
                    ),
                    Button::new(crate::i18n::t("Reload")),
                )
                .clicked()
            {
                app.synthesis.reload_voice(&entry.selection());
                ui.close();
            }
            if current && ui.button(crate::i18n::t("Unload Current Track Voice")).clicked() {
                app.unload_voice();
                ui.close();
            }
        }
        ui.separator();
        let removal = crate::ui::product_removal::Kind::Voice;
        if ui.add_enabled(!app.synthesis.library.is_scanning() && !crate::ui::product_removal::busy(ui.ctx()),
            Button::new(removal.menu_label())).clicked()
        {
            request_removal(app, ui.ctx(), entry);
            ui.close();
        }
    });
}

fn request_removal(app: &App, ctx: &Context, entry: &VoiceCatalogEntry) {
    let Some(catalog) = app.synthesis.library.catalog() else {
        return;
    };
    let versions = catalog.product_revisions(&entry.selection());
    let product = entry.product_key();
    let others = catalog
        .entries
        .iter()
        .filter(|other| other.product_key() != product)
        .map(|other| other.directory.clone())
        .collect();
    let labels = versions.iter().map(|version| crate::lformat!("Version {}", version.revision)).collect();
    let current = versions.iter().position(|version| version.revision == entry.revision).unwrap_or(0);
    let product = crate::synthesis::install::Product {
        id: entry.database_id.clone(),
        revisions: versions.iter().map(|version| version.directory.clone()).collect(),
        others,
        roots: crate::ui::product_removal::roots(app),
    };
    let name = entry.localized_display_name();
    crate::ui::product_removal::request(ctx, crate::ui::product_removal::Kind::Voice, name, labels, current, product);
}
