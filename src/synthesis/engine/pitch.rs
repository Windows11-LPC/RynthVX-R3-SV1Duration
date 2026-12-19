mod assembly;
mod growl;
mod tones;
pub(crate) mod preservation;
pub(super) use tones::apply as apply_tones;
pub(super) use growl::apply as apply_growl;
pub(super) use assembly::assemble as assemble_note_curves;

use crate::synthesis::{
    score::PreparedPhrase,
    stages::f0::{PitchResult, frontend::frame_count},
    voice::{Result, VoiceError},
};

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct DdsPitchClock {
    pub origin_seconds: f64,
    pub frame_seconds: f64,
    pub count: usize,
}

pub(super) type HostPitchSampler<'a> = dyn FnMut(DdsPitchClock) -> Result<Vec<Option<f32>>> + 'a;

pub(super) fn apply_host_dds_pitch(
    phrase: &PreparedPhrase,
    pitch: &mut PitchResult,
    sampler: &mut HostPitchSampler<'_>,
) -> Result<()> {
    let clock = DdsPitchClock {
        origin_seconds: phrase.start_seconds,
        frame_seconds: pitch.frame_seconds,
        count: pitch.pitch.len(),
    };
    if !clock.origin_seconds.is_finite() || !clock.frame_seconds.is_finite()
        || clock.frame_seconds <= 0.0 || clock.count == 0 || clock.count > 1_000_000
        || !(clock.origin_seconds + (clock.count - 1) as f64 * clock.frame_seconds).is_finite()
    {
        return Err(VoiceError::new("Invalid or oversized host DDS pitch clock"));
    }
    let values = sampler(clock)?;
    apply_host_values(&mut pitch.pitch, &values)
}

fn apply_host_values(pitch: &mut [f32], values: &[Option<f32>]) -> Result<()> {
    if values.len() != pitch.len() || values.iter().flatten().any(|value| !value.is_finite()) {
        return Err(VoiceError::new("Host pitch requires one finite value or null per model frame"));
    }
    let values: Vec<_> = values.iter().map(|value| value.unwrap_or(f32::NAN)).collect();
    apply_dds_values(pitch, &values)
}

fn apply_dds_values(pitch: &mut [f32], controls: &[f32]) -> Result<()> {
    if pitch.len() != controls.len() {
        return Err(VoiceError::new("DDS pitch control count differs from its model clock"));
    }
    for (value, &control) in pitch.iter_mut().zip(controls) {
        if control.is_finite() { *value = control; }
    }
    Ok(())
}

pub(super) fn sv2_controls(phrase: &PreparedPhrase) -> Result<Option<Vec<f32>>> {
    let Some(controls) = &phrase.pitch_controls else {
        return Ok(None);
    };
    let count = phrase.notes.iter().try_fold(0_usize, |count, note| {
        count
            .checked_add(frame_count(note)?)
            .ok_or_else(|| VoiceError::new("Pitch control frame count overflow"))
    })?;
    controls
        .sample(
            phrase.start_seconds,
            crate::synthesis::score::FRAME_SECONDS,
            count,
        )
        .map(Some)
}

pub(super) fn expressiveness(
    phrase: &PreparedPhrase,
    step: f64,
    count: usize,
) -> Result<Option<Vec<f32>>> {
    phrase
        .performance_controls
        .as_ref()
        .map(|controls| controls.sample(phrase.start_seconds, step, count))
        .transpose()
}

pub(super) fn apply_deviation(phrase:&PreparedPhrase,pitch:&mut PitchResult,frames:std::ops::Range<usize>) {
    let Some(curves)=phrase.automation.as_ref().filter(|c|c.has("pitchDelta")) else{return};
    let end=frames.end.min(pitch.pitch.len());
    for frame in frames.start..end {
        let cents=curves.value("pitchDelta",phrase.start_seconds+frame as f64*pitch.frame_seconds,0.0);
        if cents!=0.0 {pitch.pitch[frame]+=cents/100.0;}
    }
}

pub(super) fn apply_dds_curves(phrase: &PreparedPhrase, pitch: &mut PitchResult) -> Result<()> {
    let Some(controls) = &phrase.pitch_controls else {
        return Ok(());
    };
    let controls = controls.sample_with_prediction(phrase.start_seconds, pitch.frame_seconds, pitch.pitch.len(), Some(&pitch.pitch))?;
    apply_dds_values(&mut pitch.pitch, &controls)
}

#[cfg(test)]
mod host_pitch_tests {
    use super::*;
    #[test]
    fn null_values_preserve_prediction_bits_and_finite_values_replace_exactly() {
        let mut pitch = [60.25, -0.0, 61.0];
        let before = pitch.map(f32::to_bits);
        apply_host_values(&mut pitch, &[None, None, None]).unwrap();
        assert_eq!(pitch.map(f32::to_bits), before);
        apply_host_values(&mut pitch, &[Some(62.0), None, Some(-0.0)]).unwrap();
        assert_eq!(pitch.map(f32::to_bits), [62.0f32.to_bits(), (-0.0f32).to_bits(), (-0.0f32).to_bits()]);
    }
    #[test]
    fn invalid_count_or_value_cannot_partially_mutate_pitch() {
        let mut pitch = [60.0, 61.0]; let before = pitch;
        assert!(apply_host_values(&mut pitch, &[Some(62.0)]).is_err());
        assert_eq!(pitch, before);
        assert!(apply_host_values(&mut pitch, &[Some(62.0), Some(f32::INFINITY)]).is_err());
        assert_eq!(pitch, before);
    }
    #[test]
    fn ranged_deviation_and_growl_match_full_range_output() {
        let mut phrase = PreparedPhrase {
            sv1_controls: None,
            sv1_features: Default::default(),
            provider_source: Vec::new(),
            experimental_dds_expression: false,
            experimental_style_range: None,
            unison_notes: Vec::new(),
            unison: Default::default(),
            note_errors: Default::default(),
            phone_labels: Default::default(),
            vocoder_phone_labels: Default::default(),
            automation: None,
            voice_parameters: Default::default(),
            vocal_modes: None,
            mode_coefficients: None,
            pitch_controls: None,
            performance_controls: None,
            records: Vec::new(),
            notes: Vec::new(),
            f0_short_rests: Vec::new(),
            f0_post_rest_splits: Vec::new(),
            source_note_ids: Vec::new(),
            phone_sources: Vec::new(),
            dictionary_fallbacks: Default::default(),
            dictionary_marks: Default::default(),
            dictionary_timing_changes: Default::default(),
            dictionary_pitch_changes: Default::default(),
            phoneme_controls: Default::default(),
            retake_seeds: Vec::new(),
            choir_timbre_seeds: None,
            start_seconds: 0.0,
            visible_begin_seconds: 0.0,
            visible_end_seconds: None,
        };
        let mut automation = std::collections::BTreeMap::new();
        automation.insert(
            "pitchDelta".into(),
            crate::model::Automation {
                mode: "linear".into(),
                points: vec![(0, 50.0), (crate::model::QUARTER, -25.0)],
                extra: Default::default(),
            },
        );
        automation.insert(
            "growl_amplitude".into(),
            crate::model::Automation {
                mode: "linear".into(),
                points: vec![(0, 0.8), (crate::model::QUARTER, 0.4)],
                extra: Default::default(),
            },
        );
        automation.insert(
            "growl_frequency".into(),
            crate::model::Automation {
                mode: "linear".into(),
                points: vec![(0, 55.0), (crate::model::QUARTER, 75.0)],
                extra: Default::default(),
            },
        );
        let input = crate::synthesis::plan::OwnerInput {
            experiments: Default::default(),
            group_id: String::new(),
            content_offset: crate::synthesis::plan::GlobalBlick(0),
            visible_begin: crate::synthesis::plan::GlobalBlick(0),
            visible_end: None,
            section_bounds: None,
            pitch_offset: 0,
            notes: Vec::new(),
            automation,
            pitch_controls: Vec::new(),
            system_pitch_delta: None,
            group_options: Default::default(),
            voice: crate::synthesis::plan::VoiceInput {
                track_default_is_self: true,
                model_source_identity: None,
                database: Default::default(),
                instance_options: Default::default(),
                track_default_database: Default::default(),
                track_default_options: Default::default(),
                track_options: Default::default(),
                dictionary: None,
            },
            tempo: crate::synthesis::plan::TempoMapping {
                origin_seconds: 0.0,
                points: vec![crate::synthesis::plan::TempoPoint {
                    position: crate::synthesis::plan::GlobalBlick(0),
                    bpm: 120.0,
                }],
                extensions: Default::default(),
                event_extensions: Vec::new(),
            },
            sample_rate: crate::synthesis::score::SAMPLE_RATE,
            output_options: Default::default(),
            project_options: Default::default(),
        };
        phrase.automation = Some(crate::synthesis::score::PreparedAutomation::new(&input).unwrap());

        let base = PitchResult {
            frame_seconds: crate::synthesis::score::FRAME_SECONDS,
            pitch: vec![60.0; 120],
            predicted_controls: crate::synthesis::stages::f0::statistics::SamplerStatistics {
                slope: Vec::new(),
                offset: Vec::new(),
            },
        };
        let mut full = base.clone();
        apply_deviation(&phrase, &mut full, 0..120);
        apply_growl(&phrase, &mut full, 0..120).unwrap();

        let mut split = base;
        apply_deviation(&phrase, &mut split, 0..45);
        apply_growl(&phrase, &mut split, 0..45).unwrap();
        apply_deviation(&phrase, &mut split, 45..120);
        apply_growl(&phrase, &mut split, 45..120).unwrap();

        assert_eq!(
            split.pitch.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            full.pitch.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
    }
}
