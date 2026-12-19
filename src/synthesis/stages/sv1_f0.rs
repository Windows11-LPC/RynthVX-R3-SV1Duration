mod controls;
mod features;
mod frontend;
mod sampler;
mod statistics;
mod timing;

use crate::synthesis::{
    inference::{ModelRuntime, Sequence},
    stages::f0::{PitchResult, TimedPhone, frontend::FrontendNote},
    voice::{
        PreparedTree, Result, Sv1VoiceFeatures, VoiceError,
        embedded::types::{F0_ROOT_TYPE_ID, F0_WRAPPER_TYPE_ID},
    },
};

use frontend::Frontend;

#[derive(Clone, Copy)]
enum Contract {
    Compatible,
    Native { enhancement: f32 },
}

pub struct Sv1F0Stage<'a> {
    tree: &'a PreparedTree,
    frontend: Frontend<'a>,
    features: usize,
    sampler: usize,
    /// Style with the pitch model's improvisation input on, then off.
    styles: [Vec<f32>; 2],
    contract: Contract,
    defaults: controls::Defaults,
    sv1_features: Sv1VoiceFeatures,
}

impl<'a> Sv1F0Stage<'a> {
    pub fn prepare(tree: &'a PreparedTree) -> Result<Self> {
        Self::prepare_contract(tree, Contract::Compatible, &Sv1VoiceFeatures::default())
    }

    pub fn prepare_native(tree: &'a PreparedTree, enhancement: f32) -> Result<Self> {
        Self::prepare_native_with_features(tree, enhancement, &Sv1VoiceFeatures::default())
    }

    pub fn prepare_native_with_features(
        tree: &'a PreparedTree,
        enhancement: f32,
        sv1_features: &Sv1VoiceFeatures,
    ) -> Result<Self> {
        if !enhancement.is_finite() {
            return Err(VoiceError::new("Native DDS F0 enhancement must be finite"));
        }
        Self::prepare_contract(
            tree,
            Contract::Native {
                enhancement: enhancement.clamp(0.0, 1.0),
            },
            sv1_features,
        )
    }

    fn prepare_contract(
        tree: &'a PreparedTree,
        contract: Contract,
        sv1_features: &Sv1VoiceFeatures,
    ) -> Result<Self> {
        let wrapper = tree.node(tree.root_index())?;
        let payload = tree.payload(tree.root_index())?;
        if wrapper.type_id != F0_WRAPPER_TYPE_ID
            || wrapper.children.len() != 1
            || payload.len() != 16
        {
            return Err(VoiceError::new("Expected the compatible DDS F0 wrapper"));
        }
        let parameters: Vec<f32> = payload
            .as_chunks::<4>()
            .0
            .iter()
            .take(3)
            .map(|value| f32::from_le_bytes(*value))
            .collect();
        if parameters.iter().any(|value| !value.is_finite()) {
            return Err(VoiceError::new("Compatible DDS F0 controls must be finite"));
        }
        let root = tree.node(wrapper.children[0])?;
        if root.type_id != F0_ROOT_TYPE_ID
            || root.children.len() != 5
            || !tree.payload(wrapper.children[0])?.is_empty()
        {
            return Err(VoiceError::new(
                "Expected the five-child compatible DDS F0 model",
            ));
        }
        let frontend = Frontend::prepare(tree, root.children[0])?;
        let stored = tree
            .tensor(root.children[1])?
            .vector()
            .ok_or_else(|| VoiceError::new("Compatible F0 style is not a float vector"))?;
        // Project the improvisation switch (1 or 0) onto the stored style
        // before each pitch request.
        let mut runtime = ModelRuntime::new(tree);
        let mut style = |input: f32| -> Result<Vec<f32>> {
            let projection =
                runtime.execute(root.children[2], &Sequence::new(1, 1, vec![input])?, true)?;
            if projection.frames != 1 || projection.channels != stored.len() {
                return Err(VoiceError::new(
                    "Compatible F0 style projection width differs from the stored style",
                ));
            }
            Ok(stored.iter().zip(&projection.values).map(|(stored, projected)| stored + projected).collect())
        };
        let styles = [style(1.0)?, style(0.0)?];
        let (resolved_temp, resolved_pos_scale, resolved_flagged_scale) = match contract {
            Contract::Compatible => (1.0, 1.0, parameters[2]),
            Contract::Native { .. } => sv1_features
                .f0_configs
                .resolve_model_params([parameters[0], parameters[1], parameters[2]]),
        };
        Ok(Self {
            tree,
            frontend,
            features: root.children[3],
            sampler: root.children[4],
            styles,
            contract,
            defaults: controls::Defaults {
                temperature: resolved_temp,
                flagged_temperature_scale: resolved_flagged_scale,
                position_scale: resolved_pos_scale,
                expressiveness_offset: match contract {
                    Contract::Compatible => 0.0,
                    Contract::Native { .. } => sv1_features.f0_configs.expressiveness_offset,
                },
                expressiveness_scale: match contract {
                    Contract::Compatible => 1.0,
                    Contract::Native { .. } => sv1_features.f0_configs.expressiveness_scale,
                },
                position_a: match contract {
                    Contract::Compatible => f32::from_bits(0x3f7e_b852),
                    Contract::Native { .. } => sv1_features.f0_configs.position_a,
                },
            },
            sv1_features: sv1_features.clone(),
        })
    }

    pub fn note_frames(&self, notes: &[FrontendNote]) -> Result<Vec<usize>> {
        match self.contract {
            Contract::Compatible => frontend::note_frame_counts(notes, self.frontend.frame_seconds),
            Contract::Native { .. } => {
                timing::note_frame_counts(notes, self.frontend.frame_seconds)
            }
        }
    }

    pub fn frame_seconds(&self) -> f64 {
        f64::from(self.frontend.frame_seconds)
    }

    pub fn predict_singing(
        &self,
        notes: &[FrontendNote],
        phones: &[TimedPhone],
        pitch_seeds: &[u32],
        vibrato: Option<&[f32]>,
    ) -> Result<PitchResult> {
        if !matches!(self.contract, Contract::Compatible) {
            return Err(VoiceError::new(
                "Native DDS F0 requires continuous phone durations",
            ));
        }

        let phone_frames: Vec<_> = phones.iter().map(|phone| phone.frames).collect();
        self.predict(notes, None, phones, &phone_frames, pitch_seeds, vibrato, None, None, true)
    }

    pub fn predict_native(
        &self,
        notes: &[FrontendNote],
        phones: &[TimedPhone],
        phone_seconds: &[f64],
        pitch_seeds: &[u32],
        vibrato: Option<&[f32]>,
    ) -> Result<PitchResult> {
        self.predict_native_with_expression(notes, phones, phone_seconds, pitch_seeds, vibrato, None)
    }

    pub fn predict_native_with_expression(
        &self,
        notes: &[FrontendNote],
        phones: &[TimedPhone],
        phone_seconds: &[f64],
        pitch_seeds: &[u32],
        vibrato: Option<&[f32]>,
        expression: Option<&[f32]>,
    ) -> Result<PitchResult> {
        self.predict_native_impl(
            notes,
            None,
            phones,
            phone_seconds,
            pitch_seeds,
            vibrato,
            expression,
            None,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn predict_native_with_sv1(
        &self,
        notes: &[FrontendNote],
        note_languages: &[String],
        phones: &[TimedPhone],
        phone_seconds: &[f64],
        pitch_seeds: &[u32],
        vibrato: Option<&[f32]>,
        expression: Option<&[f32]>,
        enhancements: Option<&[f32]>,
        improvise: bool,
    ) -> Result<PitchResult> {
        self.predict_native_impl(
            notes,
            Some(note_languages),
            phones,
            phone_seconds,
            pitch_seeds,
            vibrato,
            expression,
            enhancements,
            improvise,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn predict_native_impl(
        &self,
        notes: &[FrontendNote],
        note_languages: Option<&[String]>,
        phones: &[TimedPhone],
        phone_seconds: &[f64],
        pitch_seeds: &[u32],
        vibrato: Option<&[f32]>,
        expression: Option<&[f32]>,
        enhancements: Option<&[f32]>,
        improvise: bool,
    ) -> Result<PitchResult> {
        if !matches!(self.contract, Contract::Native { .. }) || phone_seconds.len() != phones.len()
        {
            return Err(VoiceError::new(
                "Invalid native DDS F0 phone timing request",
            ));
        }
        let phone_frames = timing::phone_frame_counts(phone_seconds, self.frontend.frame_seconds)?;
        self.predict(
            notes,
            note_languages,
            phones,
            &phone_frames,
            pitch_seeds,
            vibrato,
            expression,
            enhancements,
            improvise,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn predict(
        &self,
        notes: &[FrontendNote],
        note_languages: Option<&[String]>,
        phones: &[TimedPhone],
        phone_frames: &[usize],
        pitch_seeds: &[u32],
        vibrato: Option<&[f32]>,
        expression: Option<&[f32]>,
        enhancements: Option<&[f32]>,
        improvise: bool,
    ) -> Result<PitchResult> {
        if notes.is_empty() || phones.is_empty() {
            return Err(VoiceError::new(
                "Compatible F0 needs aligned note, phone and duration records",
            ));
        }
        if note_languages.is_some_and(|languages| languages.len() != notes.len()) {
            return Err(VoiceError::new(
                "SV1 F0 note languages differ from its note count",
            ));
        }
        let note_frames = self.note_frames(notes)?;
        let (min_midi, max_midi) = match self.contract {
            Contract::Compatible => (36, 79),
            Contract::Native { .. } => (
                self.sv1_features.f0_configs.min_midi,
                self.sv1_features.f0_configs.max_midi,
            ),
        };
        let transpose = transposition_with_bounds(notes, min_midi, max_midi)?;
        let sv1_context = match (self.contract, note_languages) {
            (Contract::Native { .. }, Some(languages)) => Some((languages, self.sv1_features.hdvm)),
            _ => None,
        };
        let rap_active = match (self.contract, note_languages) {
            (Contract::Native { .. }, Some(languages)) => Some(
                notes
                    .iter()
                    .zip(languages)
                    .map(|(note, language)| {
                        note.performance.mode == crate::model::NoteMode::Rap
                            && self
                                .sv1_features
                                .rap_languages
                                .iter()
                                .any(|allowed| allowed == language)
                    })
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        };
        let encoded = self.frontend.encode_with_sv1(
            notes,
            phones,
            phone_frames,
            transpose,
            self.contract,
            sv1_context,
        )?;
        let features = features::execute(
            self.tree,
            self.features,
            &encoded,
            &note_frames,
            phone_frames,
            &self.styles[usize::from(!improvise)],
        )?;
        let controls = controls::prepare_with_rap_flags(
            notes,
            &note_frames,
            phones,
            phone_frames,
            features.context.frames,
            self.defaults,
            self.contract,
            pitch_seeds,
            expression,
            enhancements,
            rap_active.as_deref(),
        )?;
        let expression = controls::vibrato_with_expressiveness(
            notes,
            &note_frames,
            features.context.frames,
            vibrato,
            self.defaults.expressiveness_offset,
            self.defaults.expressiveness_scale,
        )?;
        let sampled = sampler::sample(
            self.tree,
            self.sampler,
            sampler::Request {
                source: &features.source,
                context: &features.context,
                positions: &controls.positions,
                noise: &controls.noise,
                expression: &expression,
                notes,
                note_frames: &note_frames,
                vowel_mask: &encoded.vowel_mask,
                normalizer: self.frontend.normalizer,
                transpose,
                contract: self.contract,
            },
        )?;
        let inverse = |value| {
            self.frontend
                .normalizer
                .denormalize_scalar(2, value)
                .map_err(|error| VoiceError::new(error.to_string()))
        };
        let mut pitch = Vec::with_capacity(sampled.pitch.len());
        // Both DDS contracts smooth normalized F0 before converting to MIDI.
        for frame in 0..sampled.pitch.len() {
            let left = if frame > 1 {
                sampled.pitch[frame - 1] * 0.25
            } else {
                0.0
            };
            let center = if frame > 0 {
                sampled.pitch[frame] * 0.5
            } else {
                0.0
            };
            let right = sampled.pitch.get(frame + 1).copied().unwrap_or(0.0) * 0.25;
            pitch.push(inverse(left + center + right)? - transpose);
        }
        let note_total: usize = note_frames.iter().sum();
        pitch.truncate(note_total);
        if matches!(self.contract, Contract::Native { .. }) {
            center_native_pitch(&mut pitch, notes, f64::from(self.frontend.frame_seconds))?;
        }
        let mut predicted_controls = sampled.predicted_controls;
        predicted_controls.slope.truncate(note_total);
        predicted_controls.offset.truncate(note_total);
        if pitch.iter().any(|value| !value.is_finite()) {
            return Err(VoiceError::new(
                "Compatible DDS F0 produced non-finite pitch",
            ));
        }
        Ok(PitchResult {
            pitch,
            frame_seconds: f64::from(self.frontend.frame_seconds),
            predicted_controls,
        })
    }
}

/// Applies R2 weighted pitch centering for active non-sustained notes
/// longer than 0.3 seconds whose interior weighted mean drifts beyond 0.2 semitones.
fn center_native_pitch(pitch: &mut [f32], notes: &[FrontendNote], frame_seconds: f64) -> Result<()> {
    if pitch.is_empty() || frame_seconds <= 0.0 || !frame_seconds.is_finite() {
        return Ok(());
    }
    let mut cursor_seconds = 0.0_f64;
    for note in notes {
        let note_duration = timing::duration_seconds(note)?;
        let end_seconds = cursor_seconds + note_duration;
        let is_breath = note.phones.first().is_some_and(|phone| phone == "br") && note.phones.len() == 1;
        if note.kind != 1 && note.kind != 2 && !is_breath {
            let start_frame = (cursor_seconds / frame_seconds) as usize;
            let end_frame = (end_seconds / frame_seconds) as usize;
            let frame_span = end_frame.saturating_sub(start_frame);
            let win_start = ((frame_span as f64) * 0.25 + start_frame as f64) as usize;
            let win_end = (((frame_span as f64) * 0.75 + start_frame as f64) as usize).min(pitch.len());
            if win_start < win_end {
                let mut weight_sum = 0.0_f64;
                let mut weighted_sum = 0.0_f64;
                for index in win_start..win_end {
                    let prev = if index < 2 { pitch[index] } else { pitch[index - 1] };
                    let next = if index + 1 >= pitch.len() {
                        pitch[index]
                    } else {
                        pitch[index + 1]
                    };
                    let current = f64::from(pitch[index]);
                    let weight = 1.0
                        / ((f64::from(next) - current).abs()
                            + (f64::from(prev) - current).abs()
                            + 0.1);
                    weight_sum += weight;
                    weighted_sum += current * weight;
                }
                if weight_sum > 0.0 {
                    let target_pitch = f64::from(note.pitch + note.pitch_offset);
                    let delta = target_pitch - weighted_sum / weight_sum;
                    if delta.abs() > 0.2 {
                        let duration_env = ((note_duration - 0.3) / 0.1).clamp(0.0, 1.0);
                        if duration_env > 0.0 {
                            let apply_end = end_frame.min(pitch.len());
                            for (index, pitch_value) in pitch.iter_mut().enumerate().take(apply_end).skip(start_frame) {
                                let fade_in = ((index - start_frame) as f64 / 10.0).min(1.0);
                                let fade_out = ((end_frame - index) as f64 / 10.0).min(1.0);
                                (*pitch_value) = (f64::from(*pitch_value)
                                    + fade_in * delta * duration_env * fade_out)
                                    as f32;
                            }
                        }
                    }
                }
            }
        }
        cursor_seconds = end_seconds;
    }
    Ok(())
}

fn transposition_with_bounds(notes: &[FrontendNote], min_midi: i32, max_midi: i32) -> Result<f32> {
    let mut minimum = f32::INFINITY;
    let mut maximum = f32::NEG_INFINITY;
    for note in notes {
        let pitch = note.pitch + note.pitch_offset;
        if !pitch.is_finite() {
            return Err(VoiceError::new("Compatible F0 note pitch is not finite"));
        }

        minimum = minimum.min(pitch.floor());
        maximum = maximum.max(pitch.ceil());
    }
    let min_bound = min_midi as f32;
    let max_bound = max_midi as f32;
    Ok(if minimum < min_bound {
        min_bound - minimum
    } else if maximum > max_bound {
        max_bound - maximum
    } else {
        0.0
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NotePerformance;

    fn note(pitch: f32, duration_seconds: f64, kind: u32, phones: &[&str]) -> FrontendNote {
        FrontendNote {
            leading_gap_seconds: 0.0,
            gap_prefix: Vec::new(),
            gap_suffix: 0,
            phones: phones.iter().map(|s| (*s).to_owned()).collect(),
            pitch,
            pitch_offset: 0.0,
            duration_seconds,
            frame_seconds: 0.005,
            kind,
            flag: false,
            even_syllable_duration: false,
            sv2_parts: false,
            tag: None,
            parts: 1,
            part_index: 0,
            appended_durations: Vec::new(),
            performance: NotePerformance::default(),
        }
    }

    #[test]
    fn center_native_pitch_corrects_drifted_long_notes_and_skips_short_or_sustained() {
        // 0.5s = 100 frames at 5 ms; note drifted +0.5 semitones to 60.5 -> pulls down by -0.5.
        let notes = [note(60.0, 0.5, 0, &["a"])];
        let mut pitch = vec![60.5_f32; 100];
        center_native_pitch(&mut pitch, &notes, 0.005).unwrap();
        assert!((pitch[0] - 60.5).abs() < 1e-6);
        assert!((pitch[5] - 60.25).abs() < 1e-5);
        assert!((pitch[50] - 60.0).abs() < 1e-5);
        assert!((pitch[95] - 60.25).abs() < 1e-5);

        // Short note <= 0.3s stays untouched.
        let short_notes = [note(60.0, 0.25, 0, &["a"])];
        let mut short_pitch = vec![60.5_f32; 50];
        center_native_pitch(&mut short_pitch, &short_notes, 0.005).unwrap();
        assert!(short_pitch.iter().all(|&p| (p - 60.5).abs() < 1e-6));

        // Sustained note (kind == 2), rest (kind == 1), and breath stay untouched.
        let special = [
            note(60.0, 0.5, 2, &["a"]),
            note(60.0, 0.5, 1, &["sil"]),
            note(60.0, 0.5, 0, &["br"]),
        ];
        let mut special_pitch = vec![61.0_f32; 300];
        center_native_pitch(&mut special_pitch, &special, 0.005).unwrap();
        assert!(special_pitch.iter().all(|&p| (p - 61.0).abs() < 1e-6));
    }

    #[test]
    fn transposition_respects_configured_midi_bounds() {
        let low_high = [note(40.0, 0.5, 0, &["a"]), note(84.0, 0.5, 0, &["a"])];
        assert_eq!(transposition_with_bounds(&low_high, 40, 84).unwrap(), 0.0);
        assert_eq!(transposition_with_bounds(&low_high, 36, 79).unwrap(), -5.0);
        assert_eq!(transposition_with_bounds(&low_high, 45, 90).unwrap(), 5.0);
    }
}
