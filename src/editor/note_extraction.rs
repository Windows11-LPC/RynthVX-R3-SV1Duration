use super::Editor;
use crate::model::{Group, GroupRef, Note, Parameter, QUARTER, TimeAxis, Track, TrackColor};
use rynthvx::audio_analysis::ExtractedScore;
use std::collections::BTreeSet;

/// Builds a vocal [`Track`], its main/extracted [`Group`], and [`GroupRef`] from an [`ExtractedScore`].
pub fn build_extracted_vocal_track(
    time: &TimeAxis,
    score: &ExtractedScore,
    track_index: usize,
    color: TrackColor,
    name: &str,
) -> (Track, Group, GroupRef) {
    let mut track = Track::new(track_index);
    track.name = name.into();
    track.disp_color = color;
    let language = score.detected_language.to_project_language();
    if let Some(database) = track.main_ref.database.as_object_mut() {
        database.insert("language".into(), language.id().into());
        database.insert("phoneset".into(), language.phone_set().into());
    }
    let mut group = Group::new(&track.name);
    for item in &score.notes {
        let onset = time.position_at(item.onset_seconds).max(0);
        let end = time.position_at(item.onset_seconds + item.duration_seconds);
        let mut note = Note::new(onset, (end - onset).max(QUARTER / 16), item.midi_pitch);
        if item.detune_cents != 0 {
            note.attributes
                .insert("detune".into(), item.detune_cents.into());
        }
        note.lyrics.clone_from(&item.lyric);
        group.notes.push(note);
    }
    if !score.pitch_curve_cents.is_empty() {
        let automation = group.automation_mut(&Parameter::Pitch);
        for &(seconds, cents) in &score.pitch_curve_cents {
            let position = time.position_at(seconds).max(0);
            if automation
                .points
                .last()
                .is_none_or(|(last, _)| position > *last)
            {
                automation.points.push((position, cents));
            }
        }
    }
    let begin = group.notes.iter().map(|note| note.onset).min().unwrap_or(0);
    let end = group
        .notes
        .iter()
        .map(|note| note.onset.saturating_add(note.duration))
        .max()
        .unwrap_or(begin.saturating_add(1));
    let mut reference = track.main_ref.clone();
    reference.renew_identity();
    reference.group_id = group.uuid.clone();
    reference.blick_absolute_begin = begin;
    reference.blick_absolute_end = end;
    // Extracted notes and pitch controls already use absolute project positions.
    reference.blick_offset = 0;
    (track, group, reference)
}

impl Editor {
    pub fn insert_extracted_notes(&mut self, score: &ExtractedScore) {
        if self.is_editing() {
            return;
        }
        self.begin(crate::i18n::t("Extract Notes from Audio"));
        let color = self.project.next_track_color();
        let (mut track, group, reference) = build_extracted_vocal_track(
            &self.project.time,
            score,
            self.project.tracks.len(),
            color,
            crate::i18n::t("Extracted From Audio"),
        );
        self.track = track.id;
        self.reference = Some(reference.id);
        self.selected.clear();
        self.selected_groups = BTreeSet::from([(track.id, reference.id)]);
        self.selected_tracks = BTreeSet::from([track.id]);
        self.track_anchor = track.id;
        self.track_focus = false;
        self.group_focus = false;
        track.groups.push(reference);
        self.project.library.push(group);
        self.project.tracks.push(track);
        self.finish();
    }
}
