//! Legacy mode conversion switches between generated and manual pitch after both curves are ready.
//! Keep that asynchronous conversion inside a single editor transaction.
mod sampling;

use super::App;
use crate::model::{Group, Parameter, Sv1NoteMode, pitch::erase_curves};
use eframe::egui::{Id, Key, Modal, Ui};
use std::{collections::BTreeMap, time::Duration};

pub(super) struct Pending {
    mode: Sv1NoteMode,
    ranges: Vec<(i64, i64)>,
    previous: Option<sampling::PitchSamples>,
}

impl App {
    pub(crate) fn change_sv1_note_mode(&mut self, mode: Sv1NoteMode) {
        if self.editor.is_editing() || self.sv1_mode_switch.is_some() {
            return;
        }
        let ranges = self.editor.sv1_mode_pitch_ranges(mode);
        if ranges.is_empty() {
            self.editor.set_sv1_note_mode(mode);
            return;
        }
        let reset = if mode == Sv1NoteMode::Manual {
            self.preferences.editor.reset_pitch_to_manual
        } else {
            self.preferences.editor.reset_pitch_from_manual
        };
        self.editor.begin("Change Note Mode");
        if reset {
            apply_mode(self, mode);
            if let Some(group) = self.editor.group_mut() {
                reset_pitch(group, &ranges);
            }
            self.editor.finish();
        } else {
            self.editor.transport.stop();
            self.sv1_mode_switch = Some(Pending {
                mode,
                ranges,
                previous: None,
            });
        }
    }

    /// While converting, the normal editor is read-only. Cancel or failure
    /// restores the original mode and curves; success creates one undo entry.
    pub(super) fn poll_sv1_mode_switch(&mut self, ui: &mut Ui) -> bool {
        let Some(mut pending) = self.sv1_mode_switch.take() else {
            return false;
        };
        let result = sampling::capture(self, &pending.ranges);
        match result {
            Err(error) => {
                self.editor.cancel();
                self.error = Some(error);
                return false;
            }
            Ok(Some(pitch)) => {
                if let Some(previous) = &pending.previous {
                    if let Some(group) = self.editor.group_mut() {
                        retain_pitch(group, previous, &pitch);
                    }
                    self.editor.finish();
                    return false;
                }
                apply_mode(self, pending.mode);
                pending.previous = Some(pitch);
            }
            Ok(None) => {}
        }
        ui.add_enabled_ui(false, |ui| self.draw_layout(ui, false));
        let ctx = ui.ctx();
        let mut cancel = false;
        let response = Modal::new(Id::new("sv1-mode-pitch-conversion"))
            .frame(crate::ui::prompt::form_frame())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::i18n::t("Preserving pitch while changing note mode…"));
                });
                cancel = ui.button(crate::i18n::t("CANCEL")).clicked();
            });
        cancel |= response.is_top_modal && ctx.input(|input| input.key_pressed(Key::Escape));
        if cancel {
            self.editor.cancel();
        } else {
            self.sv1_mode_switch = Some(pending);
        }
        // A conversion is an explicit operation, so it must not be suppressed
        // by the note-count limits intended for live slider/drag previews.
        if let Some(revision) = self
            .editor
            .sync_revision(usize::MAX, (i64::MAX / crate::model::QUARTER) as usize)
        {
            self.synthesis.sync_project(&self.editor.project, revision);
        }
        self.synthesis.sync_transport(false, 0.0, false);
        ctx.request_repaint_after(Duration::from_millis(50));
        true
    }
}

fn apply_mode(app: &mut App, mode: Sv1NoteMode) {
    let selected = app.editor.selected.clone();
    let reference = app.editor.active_ref().cloned();
    if let (Some(group), Some(reference)) = (app.editor.group_mut(), reference) {
        for note in &mut group.notes {
            if selected.contains(&note.id) && reference.note_range(note).is_some() {
                mode.apply(note);
            }
        }
    }
}

fn reset_pitch(group: &mut Group, ranges: &[(i64, i64)]) {
    let curve = group.automation_mut(&Parameter::Pitch);
    let original = curve.clone();
    for &(left, right) in ranges {
        curve
            .points
            .retain(|&(time, _)| time < left || time > right);
        curve.insert(
            left.saturating_sub(1),
            f64::from(original.sample(left.saturating_sub(1), 0.0)),
        );
        curve.insert(
            right.saturating_add(1),
            f64::from(original.sample(right.saturating_add(1), 0.0)),
        );
        curve.insert(left, 0.0);
        curve.insert(right, 0.0);
    }
    for &(left, right) in ranges {
        erase_curves(&mut group.pitch_controls, left, right);
        group.pitch_controls.retain(|control| match control {
            crate::model::PitchControl::Point(point) => point.pos < left || point.pos > right,
            _ => true,
        });
    }
}

fn retain_pitch(
    group: &mut Group,
    previous: &sampling::PitchSamples,
    current: &sampling::PitchSamples,
) {
    let curve = group.automation_mut(&Parameter::Pitch);
    let original = curve.clone();
    let mut points: BTreeMap<_, _> = curve.points.iter().copied().collect();
    for segment in current.segments() {
        let converted: Vec<_> = segment
            .iter()
            .filter_map(|sample| {
                let before = previous.at(sample.position)?;
                let delta = f64::from(original.sample(sample.position, 0.0));
                Some((sample.position, delta + (before - sample.midi) * 100.0))
            })
            .collect();
        let (Some(first), Some(last)) = (converted.first(), converted.last()) else {
            continue;
        };
        points.retain(|&time, _| time < first.0 || time > last.0);
        for time in [first.0.saturating_sub(1), last.0.saturating_add(1)] {
            points.insert(time, f64::from(original.sample(time, 0.0)));
        }
        points.extend(converted);
    }
    curve.points = points.into_iter().collect();
}
