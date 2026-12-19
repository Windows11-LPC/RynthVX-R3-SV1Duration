use super::{Editor, NoteClipboard, NotePasteTarget, curves};
use crate::model::{EntityId, Group, GroupRef, Note};

pub(super) struct PastePlan {
    track: EntityId,
    target: Target,
    notes: Vec<Note>,
    overlay: Box<Group>,
}

enum Target {
    Existing {
        reference: EntityId,
        group: String,
        end: i64,
    },
    New(Box<(Group, GroupRef)>),
}

impl PastePlan {
    pub(super) fn target_reference(
        editor: &Editor,
        at: i64,
        target: NotePasteTarget,
    ) -> Result<Option<&GroupRef>, String> {
        match target {
            NotePasteTarget::NewGroup => Ok(None),
            NotePasteTarget::AtPosition => Ok(editor.group_at(at).and_then(|id| {
                editor
                    .current_track()
                    .visible_references()
                    .find(|reference| reference.id == id)
            })),
            NotePasteTarget::Group(id) => editor
                .current_track()
                .visible_references()
                .find(|reference| reference.id == id)
                .map(Some)
                .ok_or_else(|| "The destination note group does not exist; cannot paste.".into()),
        }
    }
    pub(super) fn prepare(
        editor: &Editor,
        clipboard: &NoteClipboard,
        at: i64,
        destination: NotePasteTarget,
    ) -> Result<Self, String> {
        clipboard.validate()?;
        if at < 0 {
            return Err("The paste position cannot precede the project start.".into());
        }
        let track = editor.current_track();
        if track.is_instrumental() {
            return Err("Select a vocal track before pasting notes.".into());
        }
        let reference = Self::target_reference(editor, at, destination)?;
        let at = reference.map_or(at, |reference| at.max(reference.blick_absolute_begin));
        let offset = reference
            .map(|reference| reference.blick_offset)
            .unwrap_or(at);
        let mut notes = clipboard.notes.clone();
        let origin = clipboard.origin().ok_or("Invalid clipboard data.")?;
        let delta = at
            .checked_sub(offset)
            .and_then(|v| v.checked_sub(origin))
            .ok_or("Paste position is out of range.")?;
        let mut end = at;
        for note in &mut notes {
            let global = at
                .checked_add(
                    note.onset
                        .checked_sub(origin)
                        .ok_or("Paste position is out of range.")?,
                )
                .ok_or("Pasted note time is out of range.")?;
            let global_end = global
                .checked_add(note.duration)
                .ok_or("Pasted note end time is out of range.")?;
            note.onset = global
                .checked_sub(offset)
                .ok_or("Pasted group-relative time is out of range.")?;
            note.onset
                .checked_add(note.duration)
                .ok_or("Pasted group-relative end time is out of range.")?;
            note.renew_identity();
            end = end.max(global_end);
        }
        let target = if let Some(reference) = reference {
            editor
                .project
                .group(&reference.group_id)
                .ok_or("The destination note group does not exist; cannot paste.")?;
            Target::Existing {
                reference: reference.id,
                group: reference.group_id.clone(),
                end,
            }
        } else {
            let group = Group::new(&track.name);
            let mut reference = track.main_ref.clone();
            reference.renew_identity();
            reference.group_id = group.uuid.clone();
            reference.blick_absolute_begin = at;
            reference.blick_absolute_end = end;
            reference.blick_offset = at;
            reference.pitch_offset = 0;
            Target::New(Box::new((group, reference)))
        };
        let mut overlay = match &target {
            Target::Existing { group, .. } => editor.project.group(group).unwrap().clone(),
            Target::New(value) => value.0.clone(),
        };
        let minimum = offset
            .checked_neg()
            .ok_or("Paste position is out of range.")?;
        curves::paste(&mut overlay, clipboard, delta, minimum)?;
        Ok(Self {
            track: track.id,
            target,
            notes,
            overlay: Box::new(overlay),
        })
    }

    pub(super) fn apply(self, editor: &mut Editor) -> usize {
        let count = self.notes.len();
        editor.selected = self.notes.iter().map(|note| note.id).collect();
        editor.track = self.track;
        editor.group_focus = false;
        editor.track_focus = false;
        editor.selected_groups.clear();
        match self.target {
            Target::Existing {
                reference,
                group,
                end,
            } => {
                editor
                    .project
                    .group_mut(&group)
                    .unwrap()
                    .notes
                    .extend(self.notes);
                editor.reference = Some(reference);
                if let Some(track) = editor
                    .project
                    .tracks
                    .iter_mut()
                    .find(|track| track.id == self.track)
                {
                    let target = if track.main_ref.id == reference {
                        Some(&mut track.main_ref)
                    } else {
                        track
                            .groups
                            .iter_mut()
                            .find(|target| target.id == reference)
                    };
                    if let Some(target) = target
                        && target.blick_absolute_end >= 0
                    {
                        target.blick_absolute_end = target.blick_absolute_end.max(end);
                    }
                }
            }
            Target::New(target) => {
                let (mut group, reference) = *target;
                group.notes = self.notes;
                editor.reference = Some(reference.id);
                editor.project.library.push(group);
                editor
                    .project
                    .tracks
                    .iter_mut()
                    .find(|track| track.id == self.track)
                    .unwrap()
                    .groups
                    .push(reference);
            }
        }
        let group = editor.group_mut().unwrap();
        group.parameters = self.overlay.parameters;
        group.vocal_modes = self.overlay.vocal_modes;
        group.pitch_controls = self.overlay.pitch_controls;
        count
    }
}
