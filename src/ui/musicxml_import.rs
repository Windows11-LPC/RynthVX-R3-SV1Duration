use eframe::egui::*;
use std::path::Path;

pub fn dialog(
    ctx: &Context,
    source: &Path,
    project: &crate::model::Project,
    selected: &mut [bool],
    kinds: &mut [crate::midi::MidiTrackKind],
    include_expression: &mut bool,
) -> Option<bool> {
    let mut action = None;
    let mut can_import = false;
    let modal = Modal::new(Id::new("musicxml-import"))
        .frame(Frame::new().fill(crate::ui::theme::DIALOG()).corner_radius(4).inner_margin(24))
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 96.0).clamp(250.0, 560.0));
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.heading(crate::i18n::t("Import MusicXML"));
            ui.label(source.file_name().unwrap_or_default().to_string_lossy());
            let rows = project.tracks.iter().map(|track| super::import_tracks::TrackRow {
                label: format!("{} ({} notes)", track.name, track.main_group.notes.len()),
                has_notes: !track.main_group.notes.is_empty(),
            }).collect::<Vec<_>>();
            let height = (ctx.content_rect().height() - 420.0).clamp(60.0, 280.0);
            super::import_tracks::show(ui, "musicxml-import-tracks", &rows, selected, kinds, height);
            can_import = project.tracks.iter().zip(selected.iter())
                .any(|(track, selected)| *selected && !track.main_group.notes.is_empty());
            ui.checkbox(include_expression, crate::i18n::t("Import dynamics and expression"));
            ui.label(crate::i18n::t("Includes dynamics, crescendos, articulations, and detuning for voice and instrument tracks."));
            ui.label(RichText::new(crate::i18n::t("This choice is remembered for future MusicXML imports.")).small().color(crate::ui::theme::MUTED()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(can_import, Button::new(crate::i18n::t("Import"))).clicked() {
                    action = Some(true);
                }
                if ui.button(crate::i18n::t("Cancel")).clicked() {
                    action = Some(false);
                }
            });
        });
    if modal.is_top_modal && !modal.any_popup_open {
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            action = Some(false);
        } else if can_import
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter))
        {
            action = Some(true);
        }
    }
    action
}
