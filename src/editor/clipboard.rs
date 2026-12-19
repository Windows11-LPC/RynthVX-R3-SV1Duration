mod capture;
pub(super) mod curves;
mod groups;
mod merge;
mod plan;
pub(in crate::editor) mod regions;

use super::Editor;
use crate::model::*;
use plan::PastePlan;
use rynthvx::clipboard::{self, Content};
type NoteClipboard = Content;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotePasteTarget {
    AtPosition,
    Group(EntityId),
    NewGroup,
}

impl Editor {
    pub fn copy(&self, parameters: bool) -> Result<Option<String>, String> {
        let data = self.copy_content(parameters)?;
        data.as_ref().map(clipboard::write).transpose()
    }
    pub fn copy_content(&self, parameters: bool) -> Result<Option<Content>, String> {
        if self.group_focus {
            self.capture_groups()
        } else {
            self.capture_note_selection(parameters)
        }
    }
    pub(crate) fn note_paste_target(&self) -> NotePasteTarget {
        self.active_ref()
            .map_or(NotePasteTarget::AtPosition, |reference| {
                NotePasteTarget::Group(reference.id)
            })
    }
    pub(crate) fn paste_destination(
        &self,
        data: &Content,
        at: i64,
        target: NotePasteTarget,
    ) -> Result<Option<&GroupRef>, String> {
        if data.notes.is_empty() {
            Ok(self.active_ref())
        } else {
            Ok(Some(
                PastePlan::target_reference(self, at, target)?
                    .unwrap_or(&self.current_track().main_ref),
            ))
        }
    }
    pub(crate) fn paste_content_checked(
        &mut self,
        data: Content,
        at: i64,
        linked_groups: bool,
        target: NotePasteTarget,
        admit: &impl Fn(&Editor, &Content, i64, NotePasteTarget) -> Result<(), String>,
    ) -> Result<usize, String> {
        data.validate()?;
        if at < 0 {
            return Err("The paste position cannot precede the project start.".into());
        }
        if !data.groups.is_empty()
            && let Some(reference) = PastePlan::target_reference(self, at, target)?
        {
            let origin = data.origin().ok_or("Invalid clipboard data.")?;
            let merged = merge::notes(&data)?;
            let Some(merged_origin) = merged.origin() else {
                return Ok(0);
            };
            let target = NotePasteTarget::Group(reference.id);
            let at = at
                .max(reference.blick_absolute_begin)
                .checked_add(
                    merged_origin
                        .checked_sub(origin)
                        .ok_or("Paste position is out of range.")?,
                )
                .ok_or("Paste position is out of range.")?;
            return self.paste_content_checked(merged, at, false, target, admit);
        }
        if !data.groups.is_empty()
            && (!data.notes.is_empty()
                || !data.pitch_controls.is_empty()
                || !data.parameters.is_empty())
        {
            let origin = data.origin().ok_or("Invalid clipboard data.")?;
            let selection = self.selection();
            let mut next = Editor::new(self.project.clone());
            next.restore_selection(selection.clone());
            let mut groups = data.clone();
            groups.notes.clear();
            groups.pitch_controls.clear();
            groups.parameters.clear();
            let group_at = at
                .checked_add(
                    groups
                        .origin()
                        .unwrap()
                        .checked_sub(origin)
                        .ok_or("Paste position is out of range.")?,
                )
                .ok_or("Paste position is out of range.")?;
            let mut count = next.paste_groups_linked(&groups, group_at, linked_groups)?;
            next.restore_selection(selection);
            let mut inner = data;
            inner.groups.clear();
            inner.library.clear();
            inner.tracks.clear();
            let inner_at = at
                .checked_add(
                    inner
                        .origin()
                        .ok_or("Invalid clipboard data.")?
                        .checked_sub(origin)
                        .ok_or("Paste position is out of range.")?,
                )
                .ok_or("Paste position is out of range.")?;
            count += next.paste_content_checked(inner, inner_at, linked_groups, target, admit)?;
            let selected = next.selection();
            self.finish();
            self.begin("Paste");
            self.project = next.project;
            self.restore_selection(selected);
            self.finish();
            return Ok(count);
        }
        if !data.groups.is_empty() {
            return self.paste_groups_linked(&data, at, linked_groups);
        }
        admit(self, &data, at, target)?;
        if data.notes.is_empty() {
            let reference = PastePlan::target_reference(self, at, target)?
                .ok_or("Select a note group first.")?
                .clone();
            let delta = at
                .checked_sub(reference.blick_offset)
                .and_then(|v| v.checked_sub(data.origin()?))
                .ok_or("Paste position is out of range.")?;
            let mut group = self
                .project
                .group(&reference.group_id)
                .ok_or("Select a note group first.")?
                .clone();
            let minimum = reference
                .blick_offset
                .checked_neg()
                .ok_or("Paste position is out of range.")?;
            let count = curves::paste(&mut group, &data, delta, minimum)?;
            self.finish();
            self.begin("Paste");
            *self.project.group_mut(&reference.group_id).unwrap() = group;
            self.reference = Some(reference.id);
            self.finish();
            return Ok(count);
        }
        let plan = PastePlan::prepare(self, &data, at, target)?;
        self.finish();
        self.begin("Paste Notes");
        let count = plan.apply(self);
        self.finish();
        Ok(count)
    }
    pub fn duplicate_selected(&mut self, parameters: bool) -> Result<usize, String> {
        let Some(data) = self.capture_note_selection(parameters)? else {
            return Ok(0);
        };
        let reference = self.active_ref().ok_or("Select a note group first.")?;
        let at = data
            .notes
            .iter()
            .map(|n| {
                n.onset
                    .checked_add(n.duration)
                    .and_then(|t| t.checked_add(reference.blick_offset))
                    .ok_or("The selected notes' time span is out of range.")
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .max()
            .ok_or("Select notes first.")?;
        let plan = PastePlan::prepare(self, &data, at, NotePasteTarget::Group(reference.id))?;
        self.finish();
        self.begin("Duplicate Notes");
        let count = plan.apply(self);
        self.finish();
        Ok(count)
    }
}
