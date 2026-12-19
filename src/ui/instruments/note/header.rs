use crate::{
    app::App,
    model::EntityId,
    ui::{
        icons::{Icon, IconButton},
        state::{Column, DragPayload},
        theme::*,
    },
};
use eframe::egui::*;

/// Notes panel header height in pixels.
pub(in crate::ui) const HEIGHT: f32 = 66.0;

fn neighbor(app: &App, direction: isize) -> Option<EntityId> {
    if app.editor.is_editing() {
        return None;
    }
    let reference = app.editor.active_ref()?;
    let mut notes: Vec<_> = app
        .editor
        .notes()
        .iter()
        .filter(|note| reference.note_range(note).is_some())
        .collect();
    notes.sort_by_key(|note| (note.onset, note.id));
    let selected = notes
        .iter()
        .enumerate()
        .filter(|(_, note)| app.editor.selected.contains(&note.id));
    let index = if direction < 0 {
        selected.map(|(index, _)| index).min()
    } else {
        selected.map(|(index, _)| index).max()
    }?;
    notes
        .get(index.checked_add_signed(direction)?)
        .map(|note| note.id)
}

pub(in crate::ui) fn show(app: &mut App, ui: &mut Ui) {
    // 1124ff0/111ff00: note names below the title, with previous/next-note controls.
    let rect = ui.max_rect().shrink2(vec2(16.0, 10.0));
    let title = Rect::from_min_size(rect.min, vec2(rect.width(), 24.0));
    let mut title_ui = ui.new_child(UiBuilder::new().max_rect(title));
    crate::ui::section_title(
        &mut title_ui,
        crate::i18n::t("Notes"),
        DragPayload::Column(Column::Note),
    );
    let selected: Vec<_> = app
        .editor
        .notes()
        .iter()
        .filter(|note| app.editor.selected.contains(&note.id))
        .map(|note| {
            note.pitch
                + app
                    .editor
                    .active_ref()
                    .map_or(0, |reference| reference.pitch_offset)
        })
        .collect();
    let summary = match (selected.iter().min(), selected.iter().max()) {
        (Some(first), Some(last)) if first != last => format!(
            "{} – {}",
            crate::ui::pitch_name(*first),
            crate::ui::pitch_name(*last)
        ),
        (Some(pitch), _) => crate::ui::pitch_name(*pitch),
        _ => String::new(),
    };
    let summary_rect = Rect::from_min_max(
        pos2(rect.left(), title.bottom() + 8.0),
        pos2((rect.right() - 64.0).max(rect.left()), rect.bottom()),
    );
    ui.painter()
        .with_clip_rect(summary_rect.intersect(ui.clip_rect()))
        .text(
            summary_rect.left_top(),
            Align2::LEFT_TOP,
            summary,
            FontId::proportional(13.0),
            accent(ui),
        );
    let controls = Rect::from_min_size(
        pos2(rect.right() - 60.0, title.bottom() + 4.0),
        vec2(60.0, 24.0),
    );
    let mut buttons = ui.new_child(UiBuilder::new().max_rect(controls));
    buttons.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (direction, icon, label) in [
            (-1, Icon::ChevronLeft, "Previous Note"),
            (1, Icon::ChevronRight, "Next Note"),
        ] {
            let next = neighbor(app, direction);
            if ui
                .add_enabled(
                    next.is_some(),
                    IconButton::new(icon, crate::i18n::t(label)).size(vec2(28.0, 24.0)),
                )
                .clicked()
                && let Some(next) = next
            {
                app.commit_lyric();
                app.editor.selected.clear();
                app.editor.selected.insert(next);
                app.editor.group_focus = false;
                app.editor.track_focus = false;
            }
        }
    });
}
