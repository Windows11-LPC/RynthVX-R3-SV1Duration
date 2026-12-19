use crate::midi::MidiTrackKind;
use eframe::egui::*;

pub(super) struct TrackRow {
    pub label: String,
    pub has_notes: bool,
}

pub(super) fn show(
    ui: &mut Ui,
    id: &str,
    rows: &[TrackRow],
    selected: &mut [bool],
    kinds: &mut [MidiTrackKind],
    height: f32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Import all as:");
        if ui.small_button("Instrument tracks").clicked() {
            kinds.fill(MidiTrackKind::Instrument);
            changed = true;
        }
        if ui.small_button("Voice tracks").clicked() {
            kinds.fill(MidiTrackKind::Voice);
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(crate::i18n::t("Tracks to Import")).color(crate::ui::theme::MUTED()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.small_button(crate::i18n::t("Unselect All")).clicked() {
                selected.fill(false);
                changed = true;
            }
            if ui.small_button(crate::i18n::t("Select All")).clicked() {
                for (selected, row) in selected.iter_mut().zip(rows) {
                    *selected = row.has_notes;
                }
                changed = true;
            }
        });
    });
    ScrollArea::vertical()
        .id_salt(id)
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (index, ((row, selected), kind)) in rows.iter().zip(selected).zip(kinds).enumerate()
            {
                ui.horizontal(|ui| {
                    crate::ui::theme::dropdown((id, index))
                        .width(112.0)
                        .selected_text(match kind {
                            MidiTrackKind::Voice => "Voice track",
                            MidiTrackKind::Instrument => "Instrument track",
                        })
                        .show_ui(ui, |ui| {
                            changed |= ui
                                .selectable_value(
                                    kind,
                                    MidiTrackKind::Instrument,
                                    "Instrument track",
                                )
                                .changed();
                            changed |= ui
                                .selectable_value(kind, MidiTrackKind::Voice, "Voice track")
                                .changed();
                        });
                    changed |= ui
                        .add_enabled(row.has_notes, Checkbox::new(selected, &row.label))
                        .changed();
                });
            }
        });
    changed
}
