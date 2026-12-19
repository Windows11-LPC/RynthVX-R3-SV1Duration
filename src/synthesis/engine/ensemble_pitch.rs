use crate::synthesis::{
    rendered::PitchTrack,
    voice::{Result, VoiceError},
};

#[derive(Default)]
pub(super) struct EnsemblePitch {
    clock: Option<(f64, f64)>,
    sums: Vec<f32>,
    counts: Vec<u8>,
    minimum: Vec<f32>,
    maximum: Vec<f32>,
}

impl EnsemblePitch {
    pub fn add(&mut self, pitch: &PitchTrack) -> Result<()> {
        if !pitch.start_seconds.is_finite()
            || !pitch.frame_seconds.is_finite()
            || pitch.frame_seconds <= 0.0
        {
            return Err(VoiceError::new("Invalid unison pitch-display clock"));
        }
        let offset = if let Some((start, hop)) = self.clock {
            if hop != pitch.frame_seconds {
                return Err(VoiceError::new(
                    "Unison member pitch-display frame rates differ",
                ));
            }
            let frames = (pitch.start_seconds - start) / hop;
            if !frames.is_finite()
                || (frames - frames.round()).abs() > 0.0001
                || frames.abs() >= isize::MAX as f64
            {
                return Err(VoiceError::new(
                    "Unison member pitch-display origins are not aligned",
                ));
            }
            if frames < 0.0 {
                let prefix = (-frames.round()) as usize;
                let previous_length = self.sums.len();
                self.grow(
                    prefix
                        .checked_add(previous_length)
                        .ok_or_else(pitch_overflow)?,
                )?;
                self.sums.copy_within(..previous_length, prefix);
                self.counts.copy_within(..previous_length, prefix);
                self.minimum.copy_within(..previous_length, prefix);
                self.maximum.copy_within(..previous_length, prefix);
                self.sums[..prefix].fill(0.0);
                self.counts[..prefix].fill(0);
                self.minimum[..prefix].fill(f32::INFINITY);
                self.maximum[..prefix].fill(f32::NEG_INFINITY);
                self.clock = Some((pitch.start_seconds, hop));
                0
            } else {
                frames.round() as usize
            }
        } else {
            self.clock = Some((pitch.start_seconds, pitch.frame_seconds));
            0
        };
        self.grow(
            offset
                .checked_add(pitch.values.len())
                .ok_or_else(pitch_overflow)?,
        )?;
        for segment in &pitch.segments {
            if segment.start > segment.end || segment.end > pitch.values.len() {
                return Err(VoiceError::new("Invalid unison pitch display range"));
            }
            for source in segment.clone() {
                let index = offset + source;
                let value = pitch.values[source];
                if !value.is_finite() {
                    continue;
                }
                self.sums[index] += value;
                self.counts[index] = self.counts[index].checked_add(1).ok_or_else(|| {
                    VoiceError::new("Unison pitch member count exceeds the supported range")
                })?;
                self.minimum[index] = self.minimum[index].min(value);
                self.maximum[index] = self.maximum[index].max(value);
            }
        }
        Ok(())
    }

    fn grow(&mut self, length: usize) -> Result<()> {
        let additional = length.saturating_sub(self.sums.len());
        self.sums
            .try_reserve(additional)
            .map_err(|_| pitch_overflow())?;
        self.counts
            .try_reserve(additional)
            .map_err(|_| pitch_overflow())?;
        self.minimum
            .try_reserve(additional)
            .map_err(|_| pitch_overflow())?;
        self.maximum
            .try_reserve(additional)
            .map_err(|_| pitch_overflow())?;
        if additional > 0 {
            self.sums.resize(length, 0.0);
            self.counts.resize(length, 0);
            self.minimum.resize(length, f32::INFINITY);
            self.maximum.resize(length, f32::NEG_INFINITY);
        }
        Ok(())
    }

    pub fn finish(mut self, pitch: &mut PitchTrack) {
        if let Some((start, hop)) = self.clock {
            pitch.start_seconds = start;
            pitch.frame_seconds = hop;
        }
        let mut segments: Vec<std::ops::Range<usize>> = Vec::new();
        for (index, &count) in self.counts.iter().enumerate() {
            if count == 0 {
                self.sums[index] = f32::NAN;
                self.minimum[index] = f32::NAN;
                self.maximum[index] = f32::NAN;
            } else {
                self.sums[index] /= f32::from(count);
                if let Some(segment) = segments.last_mut()
                    && segment.end == index
                {
                    segment.end += 1
                } else {
                    segments.push(index..index + 1)
                }
            }
        }
        pitch.values = self.sums.into();
        pitch.segments = segments;
        pitch.unison_range = Some([self.minimum.into(), self.maximum.into()]);
    }
}

fn pitch_overflow() -> VoiceError {
    VoiceError::new("Unison pitch-display timeline or allocation overflow")
}
