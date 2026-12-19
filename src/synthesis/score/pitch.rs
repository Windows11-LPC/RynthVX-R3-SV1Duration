use crate::{
    model::pitch::PitchControl,
    synthesis::{
        plan::{GlobalBlick, OwnerInput, TempoMapping},
        voice::{Result, VoiceError},
    },
};

#[derive(Clone, Debug)]
pub struct PreparedPitchControls {
    controls: Vec<PitchControl>,
    saved: Option<super::saved_pitch::SavedPitch>,
    legacy: Option<super::sv1::pitch::LegacyPitch>,
    transpose: f64,
    tempo: TempoMapping,
    content_offset: GlobalBlick,
    pitch_offset: f32,
}

impl PreparedPitchControls {
    pub(crate) fn new(input: &OwnerInput, legacy: bool) -> Result<Option<Self>> {
        let transpose=crate::synthesis::parameters::transpose(&input.voice)?;
        let saved = if legacy { None } else { super::saved_pitch::SavedPitch::new(input)? };
        let legacy = if legacy { super::sv1::pitch::LegacyPitch::new(input)? } else { None };
        Ok((saved.is_some() || legacy.is_some() || !input.pitch_controls.is_empty()).then(|| Self {
            controls: input.pitch_controls.clone(),
            saved,
            legacy,
            transpose: f64::from(input.pitch_offset) + f64::from(transpose),
            tempo: input.tempo.clone(),
            content_offset: input.content_offset,
            pitch_offset: input.pitch_offset as f32+transpose,
        }))
    }

    pub fn sample(&self, origin: f64, step: f64, count: usize) -> Result<Vec<f32>> {
        self.sample_with_prediction(origin, step, count, None)
    }

    pub fn sample_with_prediction(&self, origin: f64, step: f64, count: usize, prediction: Option<&[f32]>) -> Result<Vec<f32>> {
        if prediction.is_some_and(|values| values.len() != count) {
            return Err(VoiceError::new("Pitch prediction differs from the control clock"));
        }
        if !origin.is_finite() || !step.is_finite() || step <= 0.0 {
            return Err(VoiceError::new("Invalid pitch control frame clock"));
        }
        let mut result = vec![f32::NAN; count];
        for control in &self.controls {
            let PitchControl::Curve(curve) = control else {
                continue;
            };
            let (begin, end) = curve
                .range()
                .ok_or_else(|| VoiceError::new("Invalid hand-drawn pitch range"))?;
            let first = ((self.seconds_at(begin)? - origin) / step)
                .floor()
                .clamp(0.0, count as f64) as usize;
            let stop = (((self.seconds_at(end)? - origin) / step).ceil() + 1.0)
                .clamp(0.0, count as f64) as usize;
            for (frame, value) in result.iter_mut().enumerate().take(stop).skip(first) {
                let global = self.tempo.position_at(origin + frame as f64 * step).0;
                let local = (i128::from(global) - i128::from(self.content_offset.0)) as f64;

                if local < begin as f64 || local >= end as f64 {
                    continue;
                }
                if let Some(pitch) = curve.sample(local) {
                    *value = self.absolute_pitch(pitch)?;
                }
            }
        }
        for control in &self.controls {
            match control {
                PitchControl::Point(point) => {
                    let frame = ((self.seconds_at(point.pos)? - origin) / step).round();
                    if frame >= 0.0 && frame < count as f64 {
                        let value = &mut result[frame as usize];
                        if value.is_nan() {
                            *value = self.absolute_pitch(point.pitch)?;
                        }
                    }
                }
                PitchControl::Curve(_) => {}
                PitchControl::Unsupported(_) => {
                    return Err(VoiceError::new(
                        "Unsupported pitch control reached synthesis",
                    ));
                }
            }
        }
        if let Some(saved) = &self.saved {
            for (frame, value) in result.iter_mut().enumerate() {
                if !value.is_nan() {
                    continue;
                }
                let global = self.tempo.position_at(origin + frame as f64 * step).0;
                let Some(local) = global.checked_sub(self.content_offset.0) else { continue; };
                if let Some(pitch) = saved.sample(local) {
                    let pitch = pitch + self.transpose;
                    if !pitch.is_finite() {
                        return Err(VoiceError::new("Invalid saved pitch value"));
                    }
                    *value = pitch.clamp(0.0, 127.0) as f32;
                }
            }
        }
        if let Some(legacy) = &self.legacy {
            for (frame, value) in result.iter_mut().enumerate() {
                if !value.is_nan() { continue; }
                let seconds = origin + frame as f64 * step;
                let global = self.tempo.position_at(seconds).0;
                let Some(local) = global.checked_sub(self.content_offset.0) else { continue; };
                let prediction = prediction.and_then(|values| values.get(frame))
                    .filter(|value| value.is_finite()).map(|value| f64::from(*value) - self.transpose);
                if let Some(pitch) = legacy.sample(local, seconds, prediction) {
                    let pitch = pitch + self.transpose;
                    if !pitch.is_finite() { return Err(VoiceError::new("Invalid SV1 pitch value")); }
                    *value = pitch.clamp(0.0, 127.0) as f32;
                }
            }
        }
        Ok(result)
    }

    fn seconds_at(&self, local: i64) -> Result<f64> {
        local
            .checked_add(self.content_offset.0)
            .map(|position| self.tempo.seconds_at(GlobalBlick(position)))
            .filter(|seconds| seconds.is_finite())
            .ok_or_else(|| VoiceError::new("Pitch control position overflows"))
    }

    fn absolute_pitch(&self, local: f64) -> Result<f32> {
        let pitch = local + f64::from(self.pitch_offset);
        if !pitch.is_finite() || !(0.0..=127.0).contains(&pitch) {
            return Err(VoiceError::new("Pitch control is outside MIDI range"));
        }
        Ok(pitch as f32)
    }
}
