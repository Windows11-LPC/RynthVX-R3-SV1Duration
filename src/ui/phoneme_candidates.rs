use crate::{app::App, model::{Language, Note, database_language}};
use eframe::egui::{self, *};
mod support;
mod resources;
pub(super) use resources::{catalog, resources, xsampa_enabled};
pub(super) use support::{spell_check, validate_text, manual_text, dictionary_text};

pub(super) fn standard_voice(app:&App)->bool {
    app.voice_selection().and_then(|key|app.synthesis.library.entry(&key))
        .and_then(|entry|entry.family).is_some_and(|family|family.is_standard())
}

pub(super) fn inherited_language(app: &App) -> Option<Language> {
    let track = &app.editor.current_track().main_ref;
    let target=app.editor.active_ref().unwrap_or(track);
    let native=app.voice_inventory().and_then(|voice|voice.configuration.as_ref()).and_then(|config|Language::parse(&config.default_language))
        .or_else(||target.database.get("language").and_then(serde_json::Value::as_str).and_then(Language::parse))
        .or_else(||track.database.get("language").and_then(serde_json::Value::as_str).and_then(Language::parse))?;
    let inherited = database_language(&track.database, native).ok()?;
    let inherited = database_language(&app.editor.active_ref().unwrap_or(track).database, inherited).ok()?;
    Some(inherited)
}

pub(super) fn language(app: &App, note: &Note) -> Option<Language> {
    match note.attributes.get("languageOverride").and_then(serde_json::Value::as_str).filter(|s|!s.is_empty()) {
        Some(value)=>Language::parse(value),None=>inherited_language(app),
    }
}

#[derive(Clone, Default)]
struct Selection { query: String, start: usize, index: usize, dismissed: bool, scroll_to_selected: bool }

#[derive(Default)]
pub(super) struct Outcome { pub handled: bool, pub changed: bool }

/// Replace only the token under the caret; all other pronunciation tokens survive.
pub(super) fn show(app: &App, ui: &mut Ui, output: &egui::text_edit::TextEditOutput,
    text: &mut String, language: Option<Language>, xsampa: bool) -> Outcome {
    let mut result = Outcome::default();
    if standard_voice(app) {return result;}
    let xsampa=xsampa && xsampa_enabled(app);
    let Some(language) = language else { return result; };
    if !output.response.has_focus() && !output.response.lost_focus() { return result; }
    let Ok(catalog) = catalog(app, ui.ctx()) else { return result; };
    let caret = output.cursor_range.map_or(text.chars().count(), |range|range.primary.index.into());
    let byte = text.char_indices().nth(caret).map_or(text.len(), |(i,_)|i);
    let start = text[..byte].char_indices().rev().find(|(_,ch)|ch.is_whitespace()).map_or(0, |(i,ch)|i+ch.len_utf8());
    let end = text[byte..].find(char::is_whitespace).map_or(text.len(), |i|byte+i);
    let query = text[start..end].to_owned();
    if query.is_empty() { return result; }
    let symbol = |entry: &crate::model::PhonemeEntry| if xsampa {entry.xsampa.clone()} else {entry.symbol.clone()};
    let inventory=if xsampa {catalog.unified()} else {catalog.for_language(language).collect()};
    let Ok(support) = support::Support::for_app(app, ui.ctx()) else { return result };
    let mut seen=std::collections::HashSet::new();
    let lower_query = query.to_lowercase();
    let mut entries: Vec<_> = inventory.into_iter().filter(|entry|seen.insert(symbol(entry)))
        .filter(|entry|support.validate(language, &symbol(entry), xsampa).is_ok())
        .filter(|entry| {
        let value = symbol(entry);
        value.contains(&query)
            || (!xsampa && value.to_lowercase().contains(&lower_query))
            || near(&value, &query)
            || entry.example.replace('*', "").to_lowercase().contains(&lower_query)
    }).collect();
    entries.sort_by_key(|entry| {
        let value = symbol(entry);
        let rank = if value == query { 0 }
            else if value.starts_with(&query) { 1 }
            else if value.contains(&query) { 2 }
            else if !xsampa && value.to_lowercase().contains(&lower_query) { 3 }
            else { 4 };
        (rank, value.len(), value.to_owned())
    });
    if entries.is_empty() { return result; }
    let id = output.response.id.with("phone-candidates");
    let mut state = ui.ctx().data_mut(|data|data.get_temp::<Selection>(id).unwrap_or_default());
    if state.query != query || state.start != start { state = Selection {query, start, ..Default::default()}; }
    state.index = state.index.min(entries.len()-1);
    let focused = output.response.has_focus();
    if focused && ui.input_mut(|i|i.consume_key(Modifiers::NONE, Key::Escape)) && !state.dismissed {
        state.dismissed = true; result.handled = true; output.response.request_focus();
    }
    if state.dismissed {
        ui.ctx().data_mut(|data|data.insert_temp(id,state)); return result;
    }
    if focused && ui.input_mut(|i|i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
        state.index = (state.index+1)%entries.len();
        state.scroll_to_selected = true;
        result.handled = true;
    }
    if focused && ui.input_mut(|i|i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
        state.index = (state.index+entries.len()-1)%entries.len();
        state.scroll_to_selected = true;
        result.handled = true;
    }
    let accept = focused && ui.input_mut(|i|i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::NONE, Key::Enter));
    let mut chosen = accept.then_some(state.index);
    let screen = ui.ctx().content_rect();
    let popup_width = 262.0_f32.min(screen.width());
    let max_list_height = (entries.len().min(8) as f32 * 25.0).min((screen.height() - 16.0).max(1.0));
    let height = max_list_height + 16.0;
    let field = output.response.rect;
    let mut top = field.top().clamp(screen.top(), (screen.bottom() - height).max(screen.top()));
    let x = if field.right() + 8.0 + popup_width <= screen.right() {
        field.right() + 8.0
    } else if field.left() - 8.0 - popup_width >= screen.left() {
        field.left() - 8.0 - popup_width
    } else {
        top = if field.bottom() + 8.0 + height <= screen.bottom() { field.bottom() + 8.0 }
            else { (field.top() - 8.0 - height).max(screen.top()) };
        field.left().clamp(screen.left(), (screen.right() - popup_width).max(screen.left()))
    };
    let scroll_to_selected = std::mem::take(&mut state.scroll_to_selected);
    let area = Area::new(id).order(Order::Foreground)
        // Screen-edge constraints must not slide the popup back over the editor.
        .constrain(false)
        .fixed_pos(pos2(x, top))
        .show(ui.ctx(), |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width((popup_width - 12.0).max(1.0));
                ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                ScrollArea::vertical()
                    .id_salt(id.with("scroll"))
                    .max_height(max_list_height)
                    .show(ui, |ui| {
                        for (index, entry) in entries.iter().enumerate() {
                            let label = format!("{}   {}   {}", symbol(entry), category_label(entry), entry.example);
                            let item = ui.selectable_label(index == state.index, label);
                            if scroll_to_selected && index == state.index {
                                item.scroll_to_me(Some(Align::Center));
                            }
                            if item.clicked() { chosen = Some(index); }
                        }
                    });
            });
        });
    let pointer_in_popup = ui.input(|i| {
        i.pointer.interact_pos().or(i.pointer.hover_pos()).is_some_and(|p| area.response.rect.contains(p))
            && (i.pointer.any_down() || i.pointer.any_released() || i.smooth_scroll_delta != Vec2::ZERO)
    });
    if pointer_in_popup {
        result.handled = true;
        output.response.request_focus();
    }
    if let Some(index) = chosen {
        let value = symbol(entries[index]);
        text.replace_range(start..end, &value);
        let caret = text[..start].chars().count()+value.chars().count();
        if let Some(mut edit) = TextEdit::load_state(ui.ctx(),output.response.id) {
            edit.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(caret))));
            edit.store(ui.ctx(), output.response.id);
        }
        state.dismissed = true; result.handled = true; result.changed = true;
        output.response.request_focus();
    }
    ui.ctx().data_mut(|data|data.insert_temp(id,state));
    result
}

fn category_label(entry: &crate::model::PhonemeEntry) -> &str {
    let key = match entry.symbol.as_str() {
        "cl" => "Phoneme_Closure",
        "vf" => "Phoneme_Vocal Fry",
        "br" => "Phoneme_Breath",
        _ => match entry.category.as_str() {
            "vowel" => "Phoneme_Vowel",
            "semivowel" => "Phoneme_Semivowel",
            "diphthong" => "Phoneme_Diphthong",
            "stop" => "Phoneme_Stop",
            "fricative" => "Phoneme_Fricative",
            "affricate" => "Phoneme_Affricate",
            "nasal" => "Phoneme_Nasal",
            "liquid" => "Phoneme_Liquid",
            "coda" => "Phoneme_Coda",
            "silence" => "Phoneme_Silence",
            _ => return &entry.category,
        },
    };
    let translated = crate::i18n::t(key);
    translated.strip_prefix("Phoneme_").unwrap_or(translated)
}

fn near(left: &str, right: &str) -> bool {
    let a: Vec<_> = left.chars().collect(); let b: Vec<_> = right.chars().collect();
    if a.len().abs_diff(b.len()) > 1 { return false; }
    let (mut i,mut j,mut edits)=(0,0,0);
    while i<a.len() && j<b.len() {
        if a[i]==b[j] {i+=1;j+=1;continue;}
        edits+=1; if edits>1 {return false;}
        if a.len()>=b.len() {i+=1;}
 if b.len()>=a.len() {j+=1;}
    }
    edits+(a.len()-i)+(b.len()-j)<=1
}
