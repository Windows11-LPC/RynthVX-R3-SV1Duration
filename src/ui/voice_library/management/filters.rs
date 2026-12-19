use super::super::language_name;
use crate::{
    app::App,
    synthesis::voice::{VoiceCatalogEntry, VoiceFamily},
    ui::{popup, theme::*},
};
use eframe::egui::*;
use std::collections::BTreeSet;

#[derive(Clone, Default)]
pub(super) struct Filters {
    kind: String,
    language: String,
    genre: String,
    gender: String,
    vendor: String,
    generation: String,
}

impl Filters {
    pub fn count(&self) -> usize {
        [
            &self.kind,
            &self.language,
            &self.genre,
            &self.gender,
            &self.vendor,
            &self.generation,
        ]
        .iter()
        .filter(|value| !value.is_empty())
        .count()
    }
    pub fn matches(&self, entry: &VoiceCatalogEntry) -> bool {
        (self.kind.is_empty() || self.kind == kind(entry))
            && (self.language.is_empty() || entry.languages.contains(&self.language))
            && (self.genre.is_empty() || entry.genres.contains(&self.genre))
            && (self.gender.is_empty() || self.gender == gender(entry))
            && (self.vendor.is_empty() || self.vendor == entry.vendor)
            && (self.generation.is_empty() || self.generation == generation(entry))
    }
}

fn kind(entry: &VoiceCatalogEntry) -> &'static str {
    if entry
        .configuration
        .as_ref()
        .is_some_and(|configuration| !configuration.speakers.is_empty())
    {
        "Choir"
    } else if matches!(entry.family, Some(VoiceFamily::R1Std | VoiceFamily::R2Std)) {
        "Standard"
    } else if entry.family.is_some() {
        "AI"
    } else {
        "Unknown"
    }
}
fn generation(entry: &VoiceCatalogEntry) -> &'static str {
    match entry.family {
        Some(VoiceFamily::R1Std) => "R1",
        Some(VoiceFamily::Sv2) => "R3",
        Some(_) => "R2",
        None => "Unknown",
    }
}
fn gender(entry: &VoiceCatalogEntry) -> &str {
    entry
        .gender
        .as_deref()
        .filter(|value| !value.is_empty())
        .unwrap_or("Unknown")
}

pub(super) fn show(app: &App, ui: &mut Ui, state: &mut super::State) {
    let count = state.filters.count();
    let button = ui.add(
        Button::new(if count == 0 {
            crate::i18n::t("Filter").to_owned()
        } else {
            crate::lformat!("Filter · {count}")
        })
        .min_size(vec2(76.0, 36.0))
        .corner_radius(4),
    );
    if button.clicked() {
        state.filter_open = !state.filter_open;
    }
    let mut open = state.filter_open;
    let panel = Popup::from_response(&button)
        .open_bool(&mut open)
        .align(RectAlign::BOTTOM_END)
        .width(560.0_f32.min((ui.ctx().content_rect().width() - 48.0).max(220.0)))
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .show(|ui| {
            popup::register_child(ui.ctx(), button.layer_id, ui.layer_id());
            let entries = app
                .synthesis
                .library
                .catalog()
                .map(|catalog| catalog.entries.as_slice())
                .unwrap_or(&[]);
            ui.spacing_mut().item_spacing = vec2(16.0, 12.0);
            ui.label(RichText::new(crate::i18n::t("Filter Voices")).strong());
            for row in 0..2 {
                ui.columns(3, |columns| {
                    if row == 0 {
                        field(
                            &mut columns[0],
                            "Type",
                            &mut state.filters.kind,
                            entries.iter().map(kind).map(str::to_owned).collect(),
                            false,
                        );
                        field(
                            &mut columns[1],
                            "Language",
                            &mut state.filters.language,
                            entries
                                .iter()
                                .flat_map(|entry| entry.languages.clone())
                                .collect(),
                            true,
                        );
                        field(
                            &mut columns[2],
                            "Genre",
                            &mut state.filters.genre,
                            entries
                                .iter()
                                .flat_map(|entry| entry.genres.clone())
                                .collect(),
                            false,
                        );
                    } else {
                        field(
                            &mut columns[0],
                            "Gender",
                            &mut state.filters.gender,
                            entries.iter().map(gender).map(str::to_owned).collect(),
                            false,
                        );
                        field(
                            &mut columns[1],
                            "Vendor",
                            &mut state.filters.vendor,
                            entries
                                .iter()
                                .map(|entry| entry.vendor.clone())
                                .filter(|value| !value.is_empty())
                                .collect(),
                            false,
                        );
                        field(
                            &mut columns[2],
                            "Generation",
                            &mut state.filters.generation,
                            entries.iter().map(generation).map(str::to_owned).collect(),
                            false,
                        );
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::t("Clear Filters")).clicked() {
                    state.filters = Filters::default();
                }
            });
        });
    if !button.clicked()
        && panel
            .as_ref()
            .is_some_and(|panel| popup::released_outside(&panel.response))
    {
        open = false;
    }
    state.filter_open = open;
    if count > 0 {
        button
            .highlight()
            .on_hover_text(crate::i18n::t("Filters enabled"));
    }
}

fn field(
    ui: &mut Ui,
    label: &str,
    selected: &mut String,
    values: BTreeSet<String>,
    language: bool,
) {
    ui.weak(crate::i18n::t(label));
    let display = if selected.is_empty() {
        crate::i18n::t("All")
    } else if language {
        language_name(selected)
    } else {
        crate::i18n::t(selected)
    };
    dropdown(("voice-filter", label))
        .width(ui.available_width())
        .selected_text(display)
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(selected, String::new(), crate::i18n::t("All"));
            for value in values {
                let display = if language {
                    language_name(&value)
                } else {
                    crate::i18n::t(&value)
                }
                .to_owned();
                ui.selectable_value(selected, value, display);
            }
        });
}
