use super::parameter_series::Series;
use crate::model::{Group, GroupRef, TimeAxis};
use serde::Serialize;
use crate::synthesis::parameters::{TONE_RATIO_MIN, TONE_RATIO_MAX};

pub(super) fn model_gain(gain_db: f32) -> f32 {
    if gain_db > -100. { 10f32.powf(gain_db * 0.05) } else { 0. }
}

pub fn transpose(reference:&GroupRef)->Result<f64,String> {
    let voice=reference.extra.get("voice");
    let read=|key:&str|->Result<f64,String> {
        voice.and_then(|v|v.get(key)).map_or(Ok(0.),|v|v.as_f64()
            .filter(|v|v.is_finite()&&v.abs()<=100_000.)
            .ok_or_else(||format!("Invalid instrument tuning: {key}")))
    };
    Ok(read("transposeSemitones")?+read("transposeCents")?/100.)
}

#[derive(Clone, Serialize)]
pub(crate) struct Performance {
    loudness: Series,
    noise: Series,
    model_gain: f32,
}

impl Performance {
    pub fn read(time: &TimeAxis, group: &Group, reference: &GroupRef, gain_db: f32) -> Result<Self, String> {
        let read = |key: &str| -> Result<f32, String> {
            reference.extra.get("voice").and_then(|v| v.get(key)).map_or(Ok(0.), |v| {
                v.as_f64().filter(|v| v.is_finite() && v.abs() <= 1_000_000.)
                    .map(|v| v as f32).ok_or_else(|| format!("Invalid instrument parameter {key}"))
            })
        };
        let curves = ["loudness", "breathiness"].map(|key| group.parameters.get(key)
            .filter(|c| !c.points.is_empty()));
        for curve in curves.iter().flatten() { curve.validate()?; }
        let span = rendered_span(group, reference);
        let series = |curve, key, range| -> Result<Series, String> {
            Ok(Series::sample(curve, read(key)?, range, span, time, reference.blick_offset))
        };
        Ok(Self { loudness: series(curves[0], "paramLoudness", (-48., 24.))?,
            noise: series(curves[1], "paramBreathiness", (-2., 2.))?,
            model_gain: model_gain(gain_db) })
    }

    fn gains(&self, frame: usize, origin: i64) -> [f32; 2] {
        let seconds = (origin as f64 + frame as f64 * 240.) / 48000.;
        let loudness = self.loudness.at(seconds);
        let noise = self.noise.at(seconds);
        [10f32.powf((f64::from(loudness - noise.max(0.) * 5.5) / 20.) as f32),
         10f32.powf((f64::from(loudness + noise * 7.5) / 20.) as f32)]
    }

    pub fn add(&self, origin: i64, control_frames: usize, players: usize, first: usize,
        input: &[f32], output: &mut [[f32; 4]]) {
        self.add_selected(origin,control_frames,players,first,input,output,None);
    }
    #[expect(clippy::too_many_arguments, reason = "Native synthesis contract keeps independent signal inputs, output buffers and cancellation explicit")]
    pub fn add_member(&self, origin:i64,control_frames:usize,players:usize,first:usize,
        input:&[f32],output:&mut[[f32;4]],member:usize) {
        self.add_selected(origin,control_frames,players,first,input,output,Some(member));
    }
    #[expect(clippy::too_many_arguments, reason = "Native synthesis contract keeps independent signal inputs, output buffers and cancellation explicit")]
    fn add_selected(&self, origin:i64,control_frames:usize,players:usize,first:usize,
        input:&[f32],output:&mut[[f32;4]],selected:Option<usize>) {
        let mut previous = usize::MAX;
        let mut low = [1.; 2];
        let mut high = low;
        let preamp = (1f32/players as f32).sqrt()*10f32.powf(0.450_000_02);
        for (i, (members, destination)) in input.chunks_exact(8*players).zip(output).enumerate() {
            let sample = first + i;
            let frame = sample / 240;
            if frame != previous {
                low = self.gains(frame.min(control_frames.saturating_sub(1)), origin);
                high = self.gains((frame + 1).min(control_frames.saturating_sub(1)), origin);
                previous = frame;
            }
            let fraction = (sample % 240) as f32 / 240.;
            let primary = low[0] * (1. - fraction) + high[0] * fraction;
            let noise = low[1] * (1. - fraction) + high[1] * fraction;
            for (index,source) in members.as_chunks::<8>().0.iter().enumerate() {
                if selected.is_some_and(|v|v!=index) {continue;}
                for c in 0..4 {
                    let primary = ((source[c] * primary) * preamp) * self.model_gain;
                    let noise = ((source[4 + c] * noise) * preamp) * self.model_gain;
                    destination[c] += primary + noise;
                }
            }
        }
    }
}

/// Group-local blick span of the notes the renderer plays (same filter as the runtime note list).
fn rendered_span(group: &Group, reference: &GroupRef) -> Option<(i64, i64)> {
    let issues = crate::synthesis::plan::note_issues::timeline(
        group.notes.iter().map(|note| (note.id, note.onset, note.duration, note.pitch, note.muted())), true);
    group.notes.iter()
        .filter(|note| !note.muted() && !issues.contains_key(&note.id))
        .filter(|note| {
            let onset = note.onset + reference.blick_offset;
            onset + note.duration > reference.blick_absolute_begin && onset < reference.visible_end()
        })
        .map(|note| (note.onset, note.onset + note.duration))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// Per-model-frame tone-shift ratio, clamp(2^(toneShift/1200), 0.7071, 1.4142), for frames starting at
/// sample `origin`; empty when every frame is unshifted.
pub(super) fn tone_shift(time: &TimeAxis, group: &Group, reference: &GroupRef, origin: i64, frames: usize)
    -> Result<Vec<f32>, String> {
    let base = reference.extra.get("voice").and_then(|v| v.get("paramToneShift")).map_or(Ok(0.), |v| {
        v.as_f64().filter(|v| v.is_finite() && v.abs() <= 1_000_000.).map(|v| v as f32)
            .ok_or_else(|| "Invalid instrument parameter paramToneShift".to_string())
    })?;
    let curve = group.parameters.get("toneShift").filter(|c| !c.points.is_empty());
    if let Some(curve) = curve { curve.validate()?; }
    let series = Series::sample(curve, base, (-800., 800.), rendered_span(group, reference), time,
        reference.blick_offset);
    let ratios: Vec<f32> = (0..frames).map(|frame| {
        let ratio = 2f32.powf(series.at((origin as f64 + frame as f64 * 240.) / 48000.) / 1200.);
        if ratio >= TONE_RATIO_MIN {
            ratio.min(TONE_RATIO_MAX)
        } else {
            TONE_RATIO_MIN
        }
    }).collect();
    Ok(if ratios.iter().all(|&r| r == 1.) { Vec::new() } else { ratios })
}
