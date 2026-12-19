use super::{engine_tag, language, selected_entry, selector, vocal_modes, weak};
use crate::{
    app::App,
    synthesis::runtime::VoiceState,
    ui::theme::*,
};
use eframe::egui::*;

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    Frame::new().inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        selector::selected_card(app, ui);
        weak(ui, crate::i18n::t("Version"));
        version(app, ui);
        weak(ui, crate::i18n::t("Preset"));
        super::style_presets::show(app, ui);
        status(app, ui);
    });
    section(ui, crate::i18n::t("Language"), |ui| language::show(app, ui));
    section(ui, crate::i18n::t("Unison"), |ui| super::unison::show(app, ui));
    section(ui, crate::i18n::t("Vocal Mode"), |ui| vocal_modes::show(app, ui));
    section(ui, crate::i18n::t("Parameters"), |ui| super::parameters::show(app, ui));
    section(ui, crate::i18n::t("Tuning"), |ui| super::tuning::show(app,ui));
    if let Some(features) = super::sv1_defaults::features(app) {
        section(ui, crate::i18n::t("Defaults - Sing Mode"), |ui| super::sv1_defaults::sing_mode(app, ui, &features));
        section(ui, crate::i18n::t("Defaults - Manual Mode"), |ui| super::sv1_defaults::manual_mode(app, ui));
    }
    if super::experiments::available(app) {
        section(ui,crate::i18n::t("Experimental controls"),|ui|super::experiments::show(app,ui));
    }
    section(ui, crate::i18n::t("Scale"), |ui| {
        crate::ui::scale::controls::panel(app, ui);
    });
}

fn version(app: &mut App, ui: &mut Ui) {
    let track=app.editor.current_track();
    let reference=app.editor.active_ref().unwrap_or(&track.main_ref);
    let requested=crate::model::effective_singer_database(&track.main_ref.database,&reference.database)
        .get("version").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
    let Some(selected) = app.voice_selection() else {
        crate::ui::panels::controls::disabled_field(ui, "", true, if app.synthesis.voice_not_installed(track,reference) {
            crate::i18n::t("NOT INSTALLED")
        }else{crate::i18n::t("Select a voice first")});
        return;
    };
    let explicit=!requested.is_empty() && requested!="-2";
    let missing=explicit && app.synthesis.library.catalog().is_some_and(|catalog|
        !catalog.entries.iter().any(|entry|entry.database_id==selected.database_id && entry.revision.to_string()==requested));
    let label = selected.revision.to_string();
    let revisions = app.synthesis.library.catalog()
        .map(|catalog| catalog.product_revisions(&selected)).unwrap_or_default();
    let tagged = engine_tag::mixed(&revisions);
    let tag = |entry: &crate::synthesis::voice::VoiceCatalogEntry| engine_tag::label(entry).filter(|_| tagged);
    let selected_tag = revisions.iter().find(|entry| entry.selection() == selected).and_then(|entry| tag(entry));
    let mut choice = None;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        ui.visuals_mut().widgets.inactive.bg_fill = BORDER();
        crate::ui::theme::set_widget_corner_radius(ui, 4);
        let response = crate::ui::theme::dropdown("voice-revision")
            .width(ui.available_width())
            .selected_text(label.clone())
            .show_ui(ui, |ui| {
                for entry in &revisions {
                    let text = entry.revision.to_string();
                    ui.add_enabled_ui(entry.availability.is_loadable(), |ui| {
                        let row = ui.selectable_label(entry.selection() == selected, text.clone());
                        if let Some(tag) = tag(entry) {engine_tag::after_text(ui, row.rect, &text, tag);}
                        if row.clicked() {choice=Some(entry.selection());ui.close();}
                    })
                    .response
                    .on_disabled_hover_text(crate::i18n::t("Synthesis is not supported for this revision"));
                }
            });
        if let Some(tag) = selected_tag {
            engine_tag::after_text(ui, response.response.rect, &label, tag);
        }
        if missing {
            response.response.on_hover_text(crate::lformat!("{} (not installed)", requested));
        }
    });
    if let Some(selection)=choice {
        app.select_voice(selection);
    }
}

fn status(app: &mut App, ui: &mut Ui) {
    let failed = matches!(app.voice_state(), VoiceState::Failed(_))
        || app.synthesis.library.settings_error().is_some()
        || app.voice_error().is_some();
    if matches!(app.voice_state(), VoiceState::Loading) || app.synthesis.library.is_scanning() {
        ui.horizontal(|ui| {
            ui.spinner();
            weak(ui, crate::i18n::t("Loading voice..."));
        });
    } else if failed {
        if ui
            .button(RichText::new(crate::i18n::t("Loading error · Manage Voices...")).color(Color32::from_rgb(218, 142, 126)))
            .clicked()
        {
            app.voice_manager = true;
        }
    } else if app.synthesis.library.catalog_error().is_some() {
        if ui.button(crate::i18n::t("Directory error · Manage Voices...")).clicked() {
            app.voice_manager = true;
        }
    } else if selected_entry(app).is_none() && ui.button(crate::i18n::t("Manage Voices...")).clicked() {
        app.voice_manager = true;
    }
}

fn section(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    let y = ui.next_widget_position().y;
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        y,
        Stroke::new(1.0, EDGE()),
    );
    Frame::new()
        .inner_margin(Margin {
            left: 16,
            right: 16,
            top: 12,
            bottom: 16,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 12.0;
            if title == crate::i18n::t("Vocal Mode") {
                let mut toggle = false;
                let mut header = collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),ui.make_persistent_id(("voice-section",title)),true)
                    .show_header(ui,|ui| {
                        toggle = ui.add(Label::new(RichText::new(title).font(section_title_font()))
                            .sense(Sense::click())).clicked();
                        super::mode_controls::snap_button(ui);
                    });
                if toggle {header.toggle();}
                header.body_unindented(|ui| {ui.set_width(ui.available_width());content(ui);});
            } else {
                CollapsingHeader::new(RichText::new(title).font(section_title_font()))
                .id_salt(("voice-section", title))
                .default_open(true)
                .show_unindented(ui, |ui| {
                    ui.set_width(ui.available_width());
                    content(ui);
                });
            }
        });
}
