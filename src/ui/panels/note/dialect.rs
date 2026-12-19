use crate::{
    app::App,
    model::{Language, Note, VietnameseDialect},
};
use eframe::egui::*;

/// Dialect picker, shown when every selected note sings Vietnamese.
pub(super) fn show(app: &mut App, ui: &mut Ui, notes: &[Note], inherited: Option<Language>) {
    let sings_vietnamese = |note: &Note| {
        let language = match note.attributes.get("languageOverride").and_then(serde_json::Value::as_str) {
            Some(id) if !id.is_empty() => Language::parse(id),
            _ => inherited,
        };
        language == Some(Language::Vietnamese)
    };
    let Some(first) = notes.first() else { return };
    if !notes.iter().all(sings_vietnamese) {
        return;
    }
    let original = VietnameseDialect::of(&first.attributes);
    let mixed = notes.iter().any(|note| VietnameseDialect::of(&note.attributes) != original);
    let mut selected = original;
    let label = if mixed { crate::i18n::t("Multiple Values") } else { crate::i18n::t(original.label()) };
    ui.add_space(6.0);
    ui.label(crate::i18n::t("Dialect"));
    let mut clicked = false;
    crate::ui::theme::dropdown("note-vietnamese-dialect")
        .width(ui.available_width())
        .selected_text(label)
        .show_ui(ui, |ui| {
            for dialect in VietnameseDialect::ALL {
                clicked |= ui.selectable_value(&mut selected, dialect, crate::i18n::t(dialect.label())).clicked();
            }
        });
    if clicked && (mixed || selected != original) {
        app.commit_lyric();
        app.editor.set_note_dialect(selected);
    }
}
