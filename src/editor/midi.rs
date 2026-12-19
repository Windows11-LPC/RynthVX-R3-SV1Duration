mod plan;

use super::Editor;
use crate::{
    midi::{MidiFile, MidiTrackKind, OverlapHandling},
    model::{Group, GroupRef, Project, Track},
};
use plan::ImportPlan;

#[derive(Clone, Copy, Debug)]
pub struct ImportSummary {
    pub tracks: usize,
    pub notes: usize,

    pub split_tracks: usize,
}

impl Editor {
    pub fn import_midi_tracks(
        &mut self,
        midi: &MidiFile,
        selected: &[usize],
        kinds: &[MidiTrackKind],
        handling: OverlapHandling,
    ) -> Result<ImportSummary, String> {
        let plan = ImportPlan::prepare(midi, selected, kinds, handling, &self.project)?;
        self.finish();
        self.begin("Import MIDI Tracks");
        let summary = self.append_midi(plan);
        self.finish();
        Ok(summary)
    }

    pub fn from_midi(
        midi: &MidiFile,
        selected: &[usize],
        kinds: &[MidiTrackKind],
        handling: OverlapHandling,
    ) -> Result<(Self, ImportSummary), String> {
        let mut blank = Project::default();
        blank.tracks.clear();
        blank.time = midi.time.clone();
        let plan = ImportPlan::prepare(midi, selected, kinds, handling, &blank)?;
        let mut editor = Self::new(Project::default());
        editor.begin("Import Midi");
        editor.project.tracks.clear();
        editor.project.time = midi.time.clone();
        let summary = editor.append_midi(plan);
        editor.finish();
        Ok((editor, summary))
    }

    fn append_midi(&mut self, plan: ImportPlan) -> ImportSummary {
        let mut first = None;
        for lane in plan.lanes {
            let mut track = Track::new(self.project.tracks.len());
            track.name = lane.name;
            track.disp_color = self.project.next_track_color();
            if lane.kind == MidiTrackKind::Instrument {
                track.instrument = Some(Default::default());
            }
            let mut group = Group::new(&track.name);
            group.notes = lane.notes;
            if lane.kind == MidiTrackKind::Instrument {
                for note in &mut group.notes {
                    note.lyrics.clear();
                    note.attributes
                        .insert("articulationsFixed".into(), false.into());
                }
            }
            let mut reference = GroupRef::new(&group, lane.end);
            reference.blick_absolute_begin = lane.start;
            reference.blick_offset = lane.start;
            first.get_or_insert((track.id, reference.id));
            track.groups.push(reference);
            self.project.library.push(group);
            self.project.tracks.push(track);
        }
        let (track, reference) = first.expect("import plan has at least one nonempty lane");
        self.track = track;
        self.reference = Some(reference);
        self.selected.clear();
        plan.summary
    }
}
