use super::scene::SceneGroup;
use crate::{
    app::App,
    model::*,
    ui::{group_geometry::clip_rect, timeline::*},
};
use eframe::egui::*;

/// Maximum silence duration highlighted in the piano roll (`QUARTER / 4` = 176,400,000 blicks);
/// gaps `<= SILENCE_INDICATOR_MAX_GAP` are shown as clickable merge indicators.
pub const SILENCE_INDICATOR_MAX_GAP: i64 = QUARTER / 4;

#[derive(Clone, Copy, Debug)]
pub struct SilenceGap {
    pub reference_id: EntityId,
    pub prev_note_id: EntityId,
    pub next_onset: i64,
    pub rect: Rect,
    pub hit_rect: Rect,
}

fn gap_pairs(notes: &[Note], reference: &GroupRef) -> Vec<(EntityId, i64, i64, i32, i32)> {
    let mut ordered: Vec<&Note> = notes
        .iter()
        .filter(|note| reference.note_range(note).is_some())
        .collect();
    ordered.sort_by_key(|note| (note.onset, note.id));

    let mut pairs = Vec::new();
    let mut trailing: Option<&Note> = None;
    let mut trailing_end = i64::MIN;
    for &note in &ordered {
        let Some(end) = note.onset.checked_add(note.duration) else {
            trailing = Some(note);
            trailing_end = i64::MAX;
            continue;
        };
        if let Some(prev) = trailing {
            let gap = note.onset - trailing_end;
            if gap > 0 && gap <= SILENCE_INDICATOR_MAX_GAP && !prev.muted() && !note.muted() {
                pairs.push((
                    prev.id,
                    trailing_end,
                    note.onset,
                    prev.pitch.min(note.pitch),
                    prev.pitch.max(note.pitch),
                ));
            }
        }
        if trailing.is_none() || note.muted() || trailing.is_some_and(Note::muted) || end >= trailing_end {
            trailing = Some(note);
            trailing_end = end;
        }
    }
    pairs
}

/// Collects visible small-gap silence indicators for visible vocal groups on the current track.
pub fn collect(app: &App, canvas: Rect, groups: &[SceneGroup]) -> Vec<SilenceGap> {
    if !app.preferences.show_silence_indicators
        || app.piano_tool.is_pitch()
        || app.editor.current_track().is_instrumental()
        || app.editor.current_track().is_instrument()
    {
        return Vec::new();
    }

    let mut gaps = Vec::new();
    for group in groups {
        let reference = &group.reference;
        let group_clip = clip_rect(reference, canvas, &app.view.piano).intersect(canvas);
        if group_clip.width() <= 0.0 {
            continue;
        }
        for (prev_note_id, prev_end, next_onset, low_pitch, high_pitch) in
            gap_pairs(&group.notes, reference)
        {
            let Some(gap_start_global) = prev_end.checked_add(reference.blick_offset) else {
                continue;
            };
            let Some(gap_end_global) = next_onset.checked_add(reference.blick_offset) else {
                continue;
            };
            let visible_start = gap_start_global.max(reference.blick_absolute_begin);
            let visible_end = gap_end_global.min(reference.visible_end());
            if visible_start >= visible_end {
                continue;
            }

            let x0 = x_at(canvas, &app.view.piano, beats(visible_start));
            let x1 = x_at(canvas, &app.view.piano, beats(visible_end));
            let left = x0.max(group_clip.left());
            let right = x1.max(x0 + 2.0).min(group_clip.right());
            if right <= left {
                continue;
            }

            let low = low_pitch + reference.pitch_offset;
            let high = high_pitch + reference.pitch_offset;
            let y0 = canvas.top() + (app.view.top_pitch - high as f32) * app.view.row_height;
            let y1 = canvas.top() + (app.view.top_pitch - (low - 1) as f32) * app.view.row_height;
            let top = y0.max(canvas.top());
            let bottom = y1.min(canvas.bottom());
            if bottom <= top {
                continue;
            }

            let rect = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
            let pad = ((6.0 - rect.width()) * 0.5).max(0.0);
            let hit_rect = Rect::from_min_max(
                pos2((left - pad).max(group_clip.left()), top),
                pos2((right + pad).min(group_clip.right()), bottom),
            );
            gaps.push(SilenceGap {
                reference_id: reference.id,
                prev_note_id,
                next_onset,
                rect,
                hit_rect,
            });
        }
    }
    gaps
}

pub fn hit(gaps: &[SilenceGap], pos: Pos2) -> Option<SilenceGap> {
    gaps.iter().copied().find(|gap| gap.hit_rect.contains(pos))
}

pub fn draw(
    app: &App,
    ui: &Ui,
    canvas: Rect,
    groups: &[SceneGroup],
    gaps: &[SilenceGap],
    hovered_gap: Option<(EntityId, EntityId)>,
) {
    if gaps.is_empty() {
        return;
    }
    for group in groups {
        let group_gaps: Vec<_> = gaps
            .iter()
            .filter(|gap| gap.reference_id == group.reference.id)
            .collect();
        if group_gaps.is_empty() {
            continue;
        }
        let painter = ui.painter().with_clip_rect(
            clip_rect(&group.reference, canvas, &app.view.piano).intersect(ui.clip_rect()),
        );
        for gap in group_gaps {
            let hovered = hovered_gap == Some((gap.reference_id, gap.prev_note_id));
            let [r, g, b, _] = crate::ui::theme::TEXT().to_array();
            let fill = Color32::from_rgba_unmultiplied(r, g, b, if hovered { 58 } else { 36 });
            let edge = Color32::from_rgba_unmultiplied(r, g, b, if hovered { 210 } else { 130 });
            painter.rect_filled(gap.rect, 0.0, fill);
            if gap.rect.width() >= 2.0 {
                let left_edge =
                    Rect::from_min_max(gap.rect.min, pos2(gap.rect.left() + 1.0, gap.rect.bottom()));
                let right_edge =
                    Rect::from_min_max(pos2(gap.rect.right() - 1.0, gap.rect.top()), gap.rect.max);
                painter.rect_filled(left_edge, 0.0, edge);
                painter.rect_filled(right_edge, 0.0, edge);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gap_present(notes: Vec<Note>) -> bool {
        let mut group = Group::new("test");
        group.notes = notes;
        let reference = GroupRef::new(&group, -1);
        !gap_pairs(&group.notes, &reference).is_empty()
    }

    #[test]
    fn highlights_gaps_up_to_quarter_over_four() {
        let mut n1 = Note::new(0, QUARTER - QUARTER / 8, 60);
        let n2 = Note::new(QUARTER, QUARTER, 62);
        assert!(gap_present(vec![n1.clone(), n2.clone()]));

        // Equal to QUARTER / 4 is still highlighted.
        n1.duration = QUARTER - QUARTER / 4;
        assert!(gap_present(vec![n1.clone(), n2.clone()]));

        // Strictly above QUARTER / 4 is not highlighted.
        n1.duration = QUARTER - QUARTER / 4 - 1;
        assert!(!gap_present(vec![n1.clone(), n2.clone()]));

        // Muted notes do not display silence indicators.
        n1.duration = QUARTER - QUARTER / 8;
        n1.attributes.insert("muted".into(), true.into());
        assert!(!gap_present(vec![n1, n2]));
    }

    #[test]
    fn keeps_visible_gap_when_shorter_overlapping_note_ends_earlier() {
        let n1 = Note::new(0, QUARTER - QUARTER / 16, 60);
        let contained = Note::new(QUARTER / 8, QUARTER / 4, 64);
        let n2 = Note::new(QUARTER, QUARTER, 62);
        let mut group = Group::new("overlap");
        group.notes = vec![n1.clone(), contained, n2];
        let reference = GroupRef::new(&group, -1);
        let pairs = gap_pairs(&group.notes, &reference);
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].0, n1.id);
        assert_eq!(pairs[0].2, QUARTER);
    }
}
