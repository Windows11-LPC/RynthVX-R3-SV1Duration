mod table;
mod create;

use super::controls::*;

use crate::{
    app::App,
    model::{Language, dictionary_name},
    ui::theme::*,
};
use eframe::egui::*;
mod advanced;
pub(crate) use advanced::show as advanced_reading;

#[derive(Clone, Default)]
struct State {
    target: u64,
    dictionary: String,
    word: String,
    phones: String,
    xsampa: bool,
    creation: Option<create::Draft>,
    error: Option<String>,
}

pub(super) fn show(app: &mut App, ui: &mut Ui, viewport_height: f32) {
    let track = app.editor.current_track();
    let reference = app.editor.active_ref().unwrap_or(&track.main_ref);
    let model = crate::model::reference_advanced_language(track,reference).map(str::to_owned);
    let native = crate::ui::phoneme_candidates::inherited_language(app);
    let variety = model.as_deref().and_then(|id| app.synthesis.library.dictionary_model(id)).map(|r|r.variety.clone());
    let matching_dictionary = model.as_deref().is_none_or(|id|app.editor.project.dictionaries.values().any(|d|d.matches_target(id,variety.as_deref().unwrap_or(id))));
    let selection_matches = app.editor.selected.is_empty() || app.editor.notes().iter()
        .filter(|note|app.editor.selected.contains(&note.id))
        .filter_map(|note|app.editor.project.note_advanced_language(track,reference,note))
        .all(|id| Some(id)==model.as_deref() || variety.as_deref().is_some_and(|v|
            app.synthesis.library.dictionary_model(id).is_some_and(|m|m.variety==v)));
    let enabled = matching_dictionary && selection_matches;
    let scope = (app.editor.instance,reference.id,model.as_deref(),native,enabled);
    ui.push_id(scope,|ui|ui.add_enabled_ui(enabled, |ui| ordinary(app, ui, viewport_height, model.as_deref(),variety.as_deref(), native)));
}

fn ordinary(app:&mut App,ui:&mut Ui,viewport_height:f32,model:Option<&str>,variety:Option<&str>,native:Option<Language>) {
    let content_top = ui.next_widget_position().y;
    let id = ui.make_persistent_id("dictionary-state");
    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<State>(id).unwrap_or_default());
    let track = app.editor.current_track();
    let target = app.editor.active_ref().unwrap_or(&track.main_ref);
    let target_id = target.id;
    let original = target
        .extra
        .get("dictionary")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    let active = ui.is_enabled();
    let applies = |d:&crate::model::PronunciationDictionary| active && match model {
        Some(id) => d.matches_target(id,variety.unwrap_or(id)),
        None => d.target_model().is_none() && native.is_none_or(|lang|d.language == lang),
    };
    let matches = |name:&str| app.editor.project.dictionaries.get(name).is_some_and(applies);
    let name = dictionary_name(track, target);
    let mismatch = !name.is_empty() && !matches(name);
    let name = if matches(name) { name.to_owned() } else { String::new() };
    if state.target != target_id || state.dictionary != name {
        state.target = target_id;
        state.dictionary.clone_from(&name);
        state.word.clear();
        state.phones.clear();
        state.xsampa=false;
        state.error = None;
    }
    padded(ui, |ui| {
        ui.weak(crate::i18n::t("Current Dictionary"));
        let mut selected = original.clone();
        let dictionary_selector = crate::ui::theme::dropdown("dictionary-select")
            .width(ui.available_width())
            .wrap_mode(TextWrapMode::Truncate)
            .selected_text(if mismatch || !ui.is_enabled() {
                ""
            } else if original.is_empty() {
                crate::i18n::t("(inherit track defaults)")
            } else {
                &original
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut selected, String::new(), crate::i18n::t("(inherit track defaults)"));
                for (name, dictionary) in &app.editor.project.dictionaries {
                    if !applies(dictionary) { continue; }
                    ui.selectable_value(&mut selected, name.clone(), name)
                        .on_hover_text(crate::i18n::t(dictionary.language.label()));
                }
            });
        if selected != original {
            app.commit_lyric();
            app.editor.select_dictionary(&selected);
        }
        pair(ui, |ui, width| {
            let create = ui.add_sized(vec2(width, 28.0), Button::new(crate::i18n::t("New...")));
            if create.clicked() {
                state.creation = if state.creation.is_some() { None } else { Some(create::Draft::new(app)) };
            }
            create::show(
                app,
                ui,
                &create,
                dictionary_selector.response.rect.width(),
                &mut state.creation,
                model,
            );
            if ui
                .add_enabled(
                    !name.is_empty(),
                    Button::new(crate::i18n::t("Remove")).min_size(vec2(width, 28.0)),
                )
                .clicked()
            {
                app.commit_lyric();
                app.editor.remove_dictionary(&name);
            }
        });
    });
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        ui.next_widget_position().y,
        Stroke::new(1.0, EDGE()),
    );
    padded(ui, |ui| {
        let dictionary = app.editor.project.dictionaries.get(&name).cloned();
        ui.add_enabled_ui(dictionary.is_some(), |ui| {
            ui.weak(crate::i18n::t("Word"));
            field(ui, &mut state.word);
            ui.weak(crate::i18n::t("Phonemes"));
            let output = TextEdit::singleline(&mut state.phones)
                .id(ui.id().with("dictionary-phonemes"))
                .desired_width(ui.available_width()).show(ui);
            let language = dictionary.as_ref().map(|dictionary| dictionary.language);
            crate::ui::phoneme_candidates::spell_check(app, ui, &output, &state.phones, language, state.xsampa);
            crate::ui::phoneme_candidates::show(app, ui, &output, &mut state.phones, language, state.xsampa);
            let enabled=ui.is_enabled() && crate::ui::phoneme_candidates::xsampa_enabled(app);
            let mut xsampa=enabled && state.xsampa;
            if ui.add_enabled(enabled,Checkbox::new(&mut xsampa,crate::i18n::t("Use X-SAMPA phonemes"))).changed()
                && let Some(language)=language
                && let Ok(catalog)=crate::ui::phoneme_candidates::catalog(app,ui.ctx()) {
                match catalog.convert(language, &state.phones, xsampa) {
                    Ok(phones) => { state.phones = phones; state.xsampa = xsampa; state.error = None; }
                    Err(error) => state.error = Some(error),
                }
            }
            pair(ui, |ui, width| {
                if ui
                    .add_enabled(
                        !state.word.trim().is_empty() && !state.phones.trim().is_empty(),
                        Button::new(crate::i18n::t("Set")).min_size(vec2(width, 28.0)),
                    )
                    .clicked()
                {
                    app.commit_lyric();
                    state.error = language.ok_or_else(|| "No phoneme language selected".to_owned())
                        .and_then(|language| crate::ui::phoneme_candidates::validate_text(
                            app, ui.ctx(), language, &state.phones, state.xsampa))
                        .and_then(|()| app.editor.set_dictionary_entry(
                            &name, &state.word, Some(&state.phones), state.xsampa)).err();
                }
                let exists = app.editor.project.dictionaries.get(&name)
                    .is_some_and(|dict| dict.entries.contains_key(state.word.trim()));
                if ui
                    .add_enabled(exists, Button::new(crate::i18n::t("Remove")).min_size(vec2(width, 28.0)))
                    .clicked()
                {
                    app.commit_lyric();
                    state.error = app
                        .editor
                        .set_dictionary_entry(&name, &state.word, None,false)
                        .err();
                    state.word.clear();
                    state.phones.clear();
                }
            });
        });
        if let Some(message) = &state.error {
            error(ui, message);
        }

        let height = (viewport_height - (ui.next_widget_position().y - content_top) - 32.0).max(60.0);
        if let Some(word) = table::show(ui, app.editor.project.dictionaries.get(&name), &state.word, height)
            && let Some(dictionary) = app.editor.project.dictionaries.get(&name) {
            state.word = word;
            state.phones = crate::ui::phoneme_candidates::dictionary_text(app, ui.ctx(), dictionary, &state.word)
                .unwrap_or_else(|_| dictionary.entries[&state.word].clone());
            state.xsampa = !dictionary.legacy_entries.contains(&state.word) && dictionary.xsampa_entries.contains(&state.word);
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
}
