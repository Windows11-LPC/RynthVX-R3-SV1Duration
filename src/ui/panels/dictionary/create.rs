use crate::{
    app::App,
    model::Language,
    ui::{language_picker::{self, Choice}, theme::*},
};
use eframe::egui::*;

#[derive(Clone)]
pub(super) struct Draft {
    name: String,
    target: Choice,
    language: Option<Language>,
    error: Option<String>,
    focus_name: bool,
    language_open: bool,
}

impl Draft {
    pub(super) fn new(app: &App) -> Self {
        Self {
            name: String::new(),
            target: Choice::Inherit,
            language: crate::ui::phoneme_candidates::inherited_language(app),
            error: None,
            focus_name: true,
            language_open: false,
        }
    }
}

pub(super) fn show(
    app: &mut App,
    ui: &Ui,
    anchor: &Response,
    width: f32,
    creation: &mut Option<Draft>,
    model: Option<&str>,
) {
    let Some(draft) = creation.as_mut() else {
        return;
    };
    let mut create = false;
    let mut cancel = false;
    let mut selection = None;
    let child_was_open = draft.language_open;
    draft.language_open = false;
    let frame = Frame::new()
        .fill(DIALOG())
        .stroke(Stroke::new(1.0, DIALOG_BORDER()))
        .corner_radius(4)
        .inner_margin(12);
    let content_width = (width - frame.total_margin().sum().x).max(1.0);
    // Keep the parent independent of popup memory: opening a ComboBox must not
    // replace the dictionary popup's open state or dismiss its draft.
    let popup = Popup::from_response(anchor)
        .id(ui.make_persistent_id("new-pronunciation-dictionary"))
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .layout(Layout::top_down(Align::Min))
        .width(width)
        .frame(frame)
        .show(|ui| {
            ui.set_width(content_width);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.add(
                Label::new(
                    RichText::new(crate::i18n::t("New Pronunciation Dictionary"))
                        .font(section_title_font()),
                )
                .wrap(),
            );
            let name = super::super::controls::popup_field(ui, &mut draft.name);
            if draft.focus_name {
                name.request_focus();
                draft.focus_name = false;
            }
            selection = target(app, ui, draft, model);
            if let Some(message) = &draft.error {
                super::super::controls::error(ui, message);
            }
            ui.horizontal_wrapped(|ui| {
                create = ui
                    .add_enabled(
                        !draft.name.trim().is_empty() && selection.is_some(),
                        Button::new(crate::i18n::t("Create")),
                    )
                    .clicked();
                cancel = ui.button(crate::i18n::t("Cancel")).clicked();
            });
        });
    let child_open = child_was_open || draft.language_open;
    if !anchor.clicked() {
        cancel |= popup.as_ref().is_some_and(|popup| crate::ui::popup::released_outside(&popup.response));
    }
    if !child_open && !anchor.clicked() {
        cancel |= ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) {
            create = !draft.name.trim().is_empty() && selection.is_some();
        }
    }
    if create && let Some((language, target)) = selection {
        app.commit_lyric();
        match app.editor.create_target_dictionary(&draft.name, language, target.as_deref()) {
            Ok(()) => {
                *creation = None;
                return;
            }
            Err(error) => draft.error = Some(error),
        }
    }
    if cancel {
        *creation = None;
    }
}

/// The dictionary's target: a voice language, or an RNNI model with the
/// voice language whose phoneme set its entries are written in.
fn target(app: &App, ui: &mut Ui, draft: &mut Draft, model: Option<&str>) -> Option<(Language, Option<String>)> {
    let config = app.voice_inventory().and_then(|voice| voice.configuration.as_ref());
    let languages: Vec<Language> = config.map_or_else(|| Language::ALL.to_vec(), |config| {
        config.supported_languages.iter().filter_map(|id| Language::parse(id)).collect()
    });
    let inherited = model.map(|id| Choice::Model(id.into())).or_else(|| {
        crate::ui::phoneme_candidates::inherited_language(app).map(|language| Choice::Native(language.id().into()))
    });
    let inherited_label = inherited.as_ref().map_or_else(
        || crate::i18n::t("Select Language").to_owned(),
        |choice| crate::lformat!("{} (default)", choice.label(app, "")),
    );
    let picked = language_picker::show(ui, app, "dictionary-target", &mut draft.target, false,
        &inherited_label, inherited.is_some(), config.map(|config| config.family), &languages);
    draft.language_open |= picked.open;
    let target = match &draft.target {
        Choice::Inherit => inherited.as_ref()?,
        selected => selected,
    };
    match target {
        Choice::Native(id) => Language::parse(id).filter(|language| languages.contains(language)).map(|language| {
            draft.language = Some(language);
            (language, None)
        }),
        Choice::Model(id) => {
            let resource = app.synthesis.library.dictionary_model(id)?;
            if !resource.supports(config?.family, &languages) {
                return None;
            }
            if draft.language.is_none_or(|language| !languages.contains(&language)) {
                draft.language = languages.first().copied();
            }
            ui.weak(crate::i18n::t("Phoneset"));
            let phoneset = dropdown("dictionary-phoneset")
                .width(ui.available_width())
                .wrap_mode(TextWrapMode::Truncate)
                .selected_text(draft.language.map_or(crate::i18n::t("Select Language"), |language| crate::i18n::t(language.label())))
                .show_ui(ui, |ui| {
                    for language in &languages {
                        ui.selectable_value(&mut draft.language, Some(*language), crate::i18n::t(language.label()));
                    }
                });
            draft.language_open |= phoneset.inner.is_some();
            Some((draft.language?, Some(resource.variety.clone())))
        }
        Choice::Inherit => None,
    }
}
