//! Evaluates legacy manual pitch during project conversion: the note transition
//! curve, note vibrato scaled by the vibrato envelope, and the pitch deviation.

use crate::model::{Automation, Group, Note, QUARTER, TimeAxis};
use serde_json::{Map, Value};

/// Per-tick vibrato rate used for notes without their own frequency.
/// Fixed relative to ticks (not scaled by tempo), giving 5 Hz at 120 BPM.
const DEFAULT_VIBRATO_CYCLES_PER_TICK: f64 = 3.543_083_900_226_757_2e-9;
/// Shortest transition window.
const MIN_TRANSITION_TICKS: f64 = (QUARTER / 256) as f64;
/// Shortest vibrato fade.
const MIN_VIBRATO_FADE_TICKS: i64 = QUARTER / 128;
/// Truncated pi precision used in the legacy vibrato phase calculation.
#[allow(clippy::approx_constant)]
const VIBRATO_PI: f64 = 3.14159;

/// Everything outside the group that its pitch depends on, taken from the
/// first reference converted for the group.
pub(super) struct GroupContext {
    /// Voice of the reference, then of its track.
    pub voices: [Option<Map<String, Value>>; 2],
    pub offset: i64,
    /// The track's own pitch deviation and vibrato envelope, which R3 adds to
    /// note groups placed on that track. `None` for a track's main group.
    pub track: Option<TrackCurves>,
}

pub(super) struct TrackCurves {
    pub pitch_delta: Option<Automation>,
    pub vibrato_env: Option<Automation>,
    pub offset: i64,
}

impl GroupContext {
    /// Voice-level note default, or the fallback when neither voice sets it.
    fn voice_default(&self, key: &str, fallback: f64) -> f64 {
        self.voices
            .iter()
            .flatten()
            .find_map(|voice| finite(voice.get(key)))
            .unwrap_or(fallback)
    }
}

fn finite(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .map(|value| f64::from(value as f32))
        .filter(|value| value.is_finite())
}

#[derive(Clone, Copy)]
struct PitchEvalNote {
    start: i64,
    end: i64,
    pitch: f64,
    offset: f64,
    left: f64,
    right: f64,
    left_depth: f64,
    right_depth: f64,
    vbr_start: i64,
    vbr_left: i64,
    vbr_right: i64,
    vbr_depth: f64,
    vbr_cycles_per_tick: f64,
    vbr_phase: f64,
}

pub(super) struct Sv1PitchEvaluator<'a> {
    notes: Vec<PitchEvalNote>,
    group: &'a Group,
    context: &'a GroupContext,
}

impl<'a> Sv1PitchEvaluator<'a> {
    pub fn new(group: &'a Group, time: &TimeAxis, context: &'a GroupContext) -> Self {
        let mut sorted: Vec<&Note> = group
            .notes
            .iter()
            .filter(|note| !note.muted() && note.lyrics != "br")
            .collect();
        sorted.sort_by_key(|note| (note.onset, note.id));
        let notes = sorted
            .into_iter()
            .filter_map(|note| eval_note(note, time, context))
            .collect();
        Self { notes, group, context }
    }

    pub fn has_notes(&self) -> bool {
        !self.notes.is_empty()
    }

    /// Pitch in semitones, including deviation and vibrato.
    pub fn pitch(&self, tick: i64) -> Option<f64> {
        let base = self.base_pitch(tick)?;
        let absolute = tick.saturating_add(self.context.offset);
        let mut delta = sample(self.group.parameters.get("pitchDelta"), tick, 0.0);
        let mut envelope = sample(self.group.parameters.get("vibratoEnv"), tick, 1.0);
        if let Some(track) = &self.context.track {
            let local = absolute.saturating_sub(track.offset);
            delta += sample(track.pitch_delta.as_ref(), local, 0.0);
            envelope *= sample(track.vibrato_env.as_ref(), local, 1.0);
        }
        Some(base + delta / 100.0 + self.vibrato(tick) * envelope)
    }

    fn base_pitch(&self, tick: i64) -> Option<f64> {
        if self.notes.is_empty() {
            return None;
        }
        let after = self.notes.partition_point(|note| note.start <= tick);
        let index = after.saturating_sub(1);
        let note = &self.notes[index];
        let previous = index.checked_sub(1).map(|i| &self.notes[i]);
        let next = self.notes.get(index + 1);
        Some(if tick >= note.end {
            match next {
                Some(next) if tick < next.start => transition(note, next, tick),
                _ => note.pitch,
            }
        } else if tick < note.start {
            note.pitch
        } else {
            let left_pitch = previous
                .filter(|p| p.end == note.start)
                .map_or(note.pitch, |p| transition(p, note, tick));
            let right_pitch = next
                .filter(|n| n.start == note.end)
                .map_or(note.pitch, |n| transition(note, n, tick));
            if previous.is_none() && next.is_some_and(|n| n.start == note.end) {
                right_pitch
            } else {
                blend(
                    left_pitch,
                    right_pitch,
                    ease(distance(tick, note.start) / distance(note.end, note.start)),
                )
            }
        })
    }

    /// Each note's vibrato overwrites earlier notes, so the last note
    /// covering `tick` takes precedence. A note's vibrato runs into the next note's
    /// timing offset.
    fn vibrato(&self, tick: i64) -> f64 {
        let last = self.notes.partition_point(|note| note.start <= tick);
        for index in (0..last).rev() {
            let note = &self.notes[index];
            let start = note.start.saturating_add(note.vbr_start.max(0));
            if start >= note.end || tick < start {
                continue;
            }
            let end = self.notes.get(index + 1).map_or(note.end, |next| {
                note.end.saturating_add(next.offset as i64)
            });
            if tick >= end {
                continue;
            }
            let elapsed = distance(tick, start);
            let rise = elapsed / note.vbr_left.max(MIN_VIBRATO_FADE_TICKS) as f64;
            let fall = (distance(end, start) - elapsed)
                / note.vbr_right.max(MIN_VIBRATO_FADE_TICKS) as f64;
            let phase = 2.0 * elapsed * VIBRATO_PI * note.vbr_cycles_per_tick + note.vbr_phase;
            return phase.sin() * rise.min(fall).min(1.0) * note.vbr_depth * 0.5;
        }
        0.0
    }
}

/// Resolves each legacy note value from the note, then the voices, then the fallback.
fn eval_note(note: &Note, time: &TimeAxis, context: &GroupContext) -> Option<PitchEvalNote> {
    let end = note.onset.checked_add(note.duration)?;
    let position = note.onset.saturating_add(context.offset);
    let bpm = time
        .tempo
        .iter()
        .rev()
        .find(|row| row.position <= position)
        .or_else(|| time.tempo.first())
        .map_or(120.0, |row| row.bpm);
    let generated = note.extra.get("systemAttributes").and_then(Value::as_object);
    let read = |key: &str| finite(note.attributes.get(key).or_else(|| generated.and_then(|g| g.get(key))));
    let voiced = |key: &str, fallback: f64| read(key).unwrap_or_else(|| context.voice_default(key, fallback));
    let ticks = |seconds: f64| ((seconds * bpm / 60.0) * QUARTER as f64) as i64;
    let window = |seconds: f64| (ticks(seconds) as f64 * 0.3).max(MIN_TRANSITION_TICKS) as i64 as f64;
    let detune = note.extra.get("detune").and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(0.0);
    Some(PitchEvalNote {
        start: note.onset,
        end,
        pitch: f64::from(note.pitch) + detune / 100.0,
        offset: ticks(read("tF0Offset").unwrap_or(0.0)) as f64,
        left: window(voiced("tF0Left", 0.07)),
        right: window(voiced("tF0Right", 0.07)),
        left_depth: voiced("dF0Left", 0.15),
        right_depth: voiced("dF0Right", 0.15),
        vbr_start: ticks(voiced("tF0VbrStart", 0.25)),
        vbr_left: ticks(voiced("tF0VbrLeft", 0.2)),
        vbr_right: ticks(voiced("tF0VbrRight", 0.2)),
        vbr_depth: voiced("dF0Vbr", 1.0),
        vbr_cycles_per_tick: read("fF0Vbr").map_or(DEFAULT_VIBRATO_CYCLES_PER_TICK, |hz| {
            hz * 60.0 / bpm / QUARTER as f64
        }),
        vbr_phase: read("pF0Vbr").unwrap_or(0.0),
    })
}

fn sample(curve: Option<&Automation>, tick: i64, default: f32) -> f64 {
    f64::from(curve.map_or(default, |curve| curve.sample(tick, default)))
}

fn distance(a: i64, b: i64) -> f64 {
    (i128::from(a) - i128::from(b)) as f64
}

fn blend(a: f64, b: f64, weight: f64) -> f64 {
    a + (b - a) * weight
}

fn ease(value: f64) -> f64 {
    (1.0 - (std::f64::consts::PI * value.clamp(0.0, 1.0)).cos()) * 0.5
}

fn transition(left: &PitchEvalNote, right: &PitchEvalNote, tick: i64) -> f64 {
    let gap = distance(right.start, left.end);
    if gap > 0.0 {
        let phase = (distance(tick, left.end) / gap - 0.5) * 20.0;
        return blend(left.pitch, right.pitch, 1.0 / (1.0 + (-phase).exp()));
    }
    let t = distance(tick, left.end) - right.offset;
    let phase = t * 3.0 / (left.right + right.left);
    let base = blend(left.pitch, right.pitch, 1.0 / (1.0 + (-phase).exp()));
    let u = t / left.right + 1.5;
    let v = t / right.left - 1.5;
    let left_depth = if right.pitch > left.pitch {
        -left.right_depth
    } else {
        left.right_depth
    };
    let right_depth = if right.pitch > left.pitch {
        right.left_depth
    } else {
        -right.left_depth
    };
    base + (-0.5 * u * u).exp() * left_depth + (-0.5 * v * v).exp() * right_depth
}
