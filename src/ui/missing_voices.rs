use crate::editor::missing_voices::MissingVoice;
use crate::synthesis::{settings::VoiceSelection, voice::VoiceCatalogEntry};
use eframe::egui::*;

pub struct Row {
    pub voice: MissingVoice,
    pub replacement: Option<VoiceSelection>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Cancel,
    OpenAsIs,
    Replace,
}

/// Renders the "Missing Voices" dialog shown when a project uses voices that are not installed.
pub fn dialog(ctx: &Context, rows: &mut [Row], candidates: &[&VoiceCatalogEntry]) -> Option<Action> {
    let mut action = None;
    let can_replace = rows.iter().any(|row| row.replacement.is_some());
    let modal = Modal::new(Id::new("missing-voices"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .corner_radius(4)
                .inner_margin(24),
        )
        .show(ctx, |ui| {
            ui.set_width(520.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.heading(crate::i18n::t("Missing Voices"));
            ui.label(crate::i18n::t(
                "This project uses voices that aren't installed on this device. You can open it as is, or choose a replacement.",
            ));
            ui.add_space(2.0);
            table(ui, rows, candidates);
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let accent = crate::ui::theme::accent(ui);
                let replace = Button::new(
                    RichText::new(crate::i18n::t("Replace and Open")).color(crate::ui::theme::CANVAS()),
                )
                .corner_radius(4);
                if crate::ui::prompt::action_button(ui, replace, vec2(148.0, 30.0), can_replace, accent)
                    .clicked()
                {
                    action = Some(Action::Replace);
                }
                if ui
                    .add_sized(vec2(120.0, 30.0), Button::new(crate::i18n::t("Open As Is")))
                    .clicked()
                {
                    action = Some(Action::OpenAsIs);
                }
            });
        });

    if modal.is_top_modal && !modal.any_popup_open {
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            action = Some(Action::Cancel);
        } else if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) {
            action = Some(if can_replace { Action::Replace } else { Action::OpenAsIs });
        }
    }
    action
}

fn table(ui: &mut Ui, rows: &mut [Row], candidates: &[&VoiceCatalogEntry]) {
    let header = |ui: &mut Ui, text: &str| {
        ui.label(RichText::new(text).color(crate::ui::theme::MUTED()));
    };
    ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        Grid::new("missing-voices-table")
            .num_columns(3)
            .spacing([16.0, 8.0])
            .min_col_width(80.0)
            .show(ui, |ui| {
                header(ui, crate::i18n::t("VOICE"));
                header(ui, crate::i18n::t("Used by"));
                header(ui, crate::i18n::t("Replace with"));
                ui.end_row();
                for (index, row) in rows.iter_mut().enumerate() {
                    ui.add(Label::new(row.voice.label()).truncate()).on_hover_text(&row.voice.id);
                    ui.label(track_count(row.voice.tracks));
                    replacement_picker(ui, index, row, candidates);
                    ui.end_row();
                }
            });
    });
}

fn track_count(tracks: usize) -> String {
    if tracks == 1 {
        crate::i18n::t("1 track").into()
    } else {
        crate::lformat!("{} tracks", tracks)
    }
}

fn replacement_picker(ui: &mut Ui, index: usize, row: &mut Row, candidates: &[&VoiceCatalogEntry]) {
    let selected = row.replacement.as_ref().and_then(|selection| {
        candidates
            .iter()
            .find(|entry| entry.database_id == selection.database_id && entry.revision == selection.revision)
    });
    let text = selected.map_or(crate::i18n::t("Keep original"), |entry| entry.localized_display_name());
    crate::ui::theme::dropdown(("missing-voice-replacement", index))
        .width(200.0)
        .selected_text(text)
        .show_ui(ui, |ui| {
            if ui
                .selectable_label(row.replacement.is_none(), crate::i18n::t("Keep original"))
                .clicked()
            {
                row.replacement = None;
            }
            for entry in candidates {
                let chosen = selected.is_some_and(|s| std::ptr::eq(*s, *entry));
                if ui.selectable_label(chosen, entry.localized_display_name()).clicked() {
                    row.replacement = Some(VoiceSelection {
                        database_id: entry.database_id.clone(),
                        revision: entry.revision,
                    });
                }
            }
        });
}
