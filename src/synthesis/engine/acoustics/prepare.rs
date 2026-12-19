use super::{PreparedRenderAcoustics, StageTimings};
use crate::synthesis::{
    engine::{PreparedAcoustics, PreparedModelFeatures, RenderStage, models},
    score::PreparedPhrase,
    stages::{
        compatible_duration::CompatibleDurationStage,
        f0::{F0Stage, PitchInputControls, TimedPhone},
        sv1_duration::Sv1DurationStage,
        timbre::TimbreNetwork,
    },
    voice::{PreparedVoice, Result, VoiceError, VoiceFamily},
};
use std::time::Instant;

pub fn prepare_acoustics(
    voice: &PreparedVoice,
    duration_identity: Option<u64>,
    phrase: &PreparedPhrase,
    checkpoint: impl FnMut(RenderStage) -> Result<()>,
 ) -> Result<PreparedRenderAcoustics> {
    prepare_acoustics_with_host(voice, duration_identity, phrase, checkpoint, None)
}

pub(super) fn prepare_acoustics_with_host(
    voice: &PreparedVoice,
    duration_identity: Option<u64>,
    phrase: &PreparedPhrase,
    mut checkpoint: impl FnMut(RenderStage) -> Result<()>,
    host_pitch: Option<&mut crate::synthesis::engine::pitch::HostPitchSampler<'_>>,
) -> Result<PreparedRenderAcoustics> {
    let _floating_point = crate::synthesis::execution::FloatingPointScope::new();
    if phrase.records.is_empty()
        || phrase.records.len() != phrase.notes.len()
        || phrase.retake_seeds.len() != phrase.notes.len()
        || phrase.choir_timbre_seeds.as_ref().is_some_and(|seeds| seeds.len() != phrase.notes.len())
    {
        return Err(VoiceError::new(
            "Synthesis requires matching nonempty note records",
        ));
    }
    let mut prepared_phrase = phrase.clone();
    prepared_phrase.mode_coefficients = crate::synthesis::vocal_modes::for_phrase(voice,phrase)?;
    let duration_seeds: Vec<_> = phrase
        .retake_seeds
        .iter()
        .map(|seeds| seeds.unwrap_or_default().duration)
        .collect();
    let pitch_seeds: Vec<_> = phrase
        .retake_seeds
        .iter()
        .map(|seeds| seeds.map(|seeds| seeds.pitch))
        .collect();
    let dds_pitch_seeds: Vec<_> = pitch_seeds.iter().map(|seed| seed.unwrap_or(0)).collect();
    checkpoint(RenderStage::Duration)?;
    let started = Instant::now();
    #[cfg(feature = "synth-profile")]
    let profile = crate::synthesis::profiling::span("stage.duration");
    let mut duration = match voice.family {
        VoiceFamily::R1Std | VoiceFamily::R2Std => return Err(VoiceError::new("STD banks use their dedicated duration backend")),
        VoiceFamily::Sv1 => {
            if duration_identity.is_some() {
                return Err(VoiceError::new(
                    "SV1 duration does not accept an identity condition",
                ));
            }
            let native = Sv1DurationStage::prepare(voice.model("duration")?)?
                .predict_explicit_with_scales(&phrase.records, phrase.sv1_controls.as_ref().map(|controls| controls.duration_scales.as_slice()))?;
            if native.record_seconds.len() != prepared_phrase.notes.len() {
                return Err(VoiceError::new(
                    "SV1 derived note durations differ from the phrase",
                ));
            }
            native.result
        }
        VoiceFamily::Sv2Compatible => CompatibleDurationStage::prepare(
            voice.model("duration")?,
            models::required_identity(duration_identity)?,
        )?
        .predict_explicit(&phrase.records)?,
        VoiceFamily::Sv2 => voice.predict_sv2_duration(
            phrase, &duration_seeds, duration_identity,
            prepared_phrase.voice_parameters.consonant_duration,
        )?,
    };
    if voice.family==VoiceFamily::Sv2 {
        crate::synthesis::engine::articulation::restore(&mut prepared_phrase, &mut duration)?;
        crate::synthesis::score::gaps::publish(&prepared_phrase, &mut duration, voice.phoneme_model()?)?;
        crate::synthesis::score::vietnamese::apply_timing(&prepared_phrase, &mut duration, voice.phoneme_model()?)?;
        crate::synthesis::score::phonemes::apply(&prepared_phrase,&mut duration)?;
    }
    crate::synthesis::advanced_dictionary::prosody::duration(&mut prepared_phrase,&mut duration);
    let phrase = &prepared_phrase;
    if duration
        .prediction
        .phones
        .iter()
        .any(|phone| phone.used_silence_fallback)
    {
        return Err(VoiceError::new(
            "A requested phoneme is absent from the duration model",
        ));
    }
    let duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    #[cfg(feature = "synth-profile")]
    drop(profile);
    let phones: Vec<_> = duration
        .durations
        .iter()
        .map(|phone| {
            let record = &phrase.records[phone.record_index];
            let source = &record.phones[phone.phone_index];
            TimedPhone {
                xsampa:source.xsampa,
                note_index: phone.record_index,
                language: source.language.clone(),
                token: source.token.clone(),
                frames: phone.frames,
            }
        })
        .collect();
    let mut note_frames = vec![0_usize; phrase.notes.len()];
    for phone in &phones {
        note_frames[phone.note_index] = note_frames[phone.note_index]
            .checked_add(phone.frames)
            .ok_or_else(|| VoiceError::new("Synthesis frame count overflow"))?;
    }
    if note_frames.iter().sum::<usize>() < 4 {
        return Err(VoiceError::new(
            "A synthesis phrase must contain at least four 5 ms frames",
        ));
    }
    checkpoint(RenderStage::Pitch)?;
    let started = Instant::now();
    #[cfg(feature = "synth-profile")]
    let profile = crate::synthesis::profiling::span("stage.pitch");
    let (mut pitch, pitch_features) = match voice.family {
        VoiceFamily::R1Std | VoiceFamily::R2Std => return Err(VoiceError::new("STD banks use their dedicated pitch backend")),
        VoiceFamily::Sv1 => {
            let seconds = duration
                .durations
                .iter()
                .map(|phone| phone.duration_seconds)
                .collect::<Vec<_>>();
            let note_languages = prepared_phrase
                .records
                .iter()
                .map(|record| {
                    record
                        .phones
                        .first()
                        .map(|phone| phone.language.clone())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>();
            let stage = models::dds_pitch(voice)?;
            let expressiveness = crate::synthesis::engine::pitch::expressiveness(
                &prepared_phrase,
                stage.frame_seconds(),
                stage.note_frames(&prepared_phrase.notes)?.iter().sum(),
            )?;
            let sv1_enhancements = prepared_phrase
                .sv1_controls
                .as_ref()
                .map(|controls| controls.f0_enhancements(voice.f0_enhancement.unwrap_or(0.0)));
            (
                stage.predict_native_with_sv1(
                    &prepared_phrase.notes,
                    &note_languages,
                    &phones,
                    &seconds,
                    &dds_pitch_seeds,
                    expressiveness.as_deref(),
                    prepared_phrase.sv1_controls.as_ref().map(|controls| controls.pitch_expression.as_slice()),
                    sv1_enhancements.as_deref(),
                    prepared_phrase.sv1_controls.as_ref().is_none_or(|controls| controls.improvise),
                )?,
                None,
            )
        }
        VoiceFamily::Sv2Compatible => {
            let stage = models::dds_pitch(voice)?;
            let expressiveness = crate::synthesis::engine::pitch::expressiveness(
                phrase,
                stage.frame_seconds(),
                stage.note_frames(&phrase.notes)?.iter().sum(),
            )?;
            (
                stage.predict_singing(
                    &phrase.notes,
                    &phones,
                    &dds_pitch_seeds,
                    expressiveness.as_deref(),
                )?,
                None,
            )
        }
        VoiceFamily::Sv2 => {
            let stage = F0Stage::prepare(voice.model("f0")?, voice.speaker)?;
            let pitch_seeds: Vec<_> = phrase.retake_seeds.iter().map(|seeds| seeds.map(|seeds| seeds.pitch)).collect();
            let features = stage.prepare_features(&phrase.notes, &phones)?;
            let controls = crate::synthesis::engine::pitch::sv2_controls(phrase)?;
            let expressiveness = crate::synthesis::engine::pitch::expressiveness(
                phrase,
                crate::synthesis::score::FRAME_SECONDS,
                note_frames.iter().sum(),
            )?;
            let pitch = stage.predict_singing_prepared(
                &phrase.notes,
                &phones,
                &features,
                PitchInputControls {
                    vocal_modes: prepared_phrase.mode_coefficients.as_ref(),
                    pitch_seeds: Some(&pitch_seeds),
                    absolute_pitch: controls.as_deref(),
                    expressiveness: expressiveness.as_deref(),
                    post_rest_splits: &phrase.f0_post_rest_splits,
                },
                None,
            )?;
            (pitch, Some(features))
        }
    };
    let note_pitch = if voice.family == VoiceFamily::Sv2 {
        Some(crate::synthesis::engine::pitch::preservation::NotePitchCache::capture(
            &prepared_phrase, &pitch.pitch,
        )?)
    } else {
        None
    };
    if host_pitch.is_none() {
        crate::synthesis::advanced_dictionary::prosody::pitch(&mut prepared_phrase,&duration,&mut pitch)?;
    }
    // Pitch prosody records the phones it reshaped on the phrase.
    let phrase = &prepared_phrase;
    if voice.family != VoiceFamily::Sv2 {
        crate::synthesis::engine::pitch::apply_dds_curves(&prepared_phrase, &mut pitch)?;
    }
    if let Some(sampler) = host_pitch {
        crate::synthesis::engine::pitch::apply_host_dds_pitch(&prepared_phrase, &mut pitch, sampler)?;
    }
    let frames = 0..pitch.pitch.len();
    crate::synthesis::engine::pitch::apply_deviation(&prepared_phrase, &mut pitch, frames.clone());
    crate::synthesis::engine::pitch::apply_tones(&prepared_phrase, &mut pitch, frames.clone())?;
    crate::synthesis::engine::pitch::apply_growl(&prepared_phrase, &mut pitch, frames)?;
    let pitch_ms = started.elapsed().as_secs_f64() * 1000.0;
    #[cfg(feature = "synth-profile")]
    drop(profile);

    checkpoint(RenderStage::Timbre)?;
    let started = Instant::now();
    #[cfg(feature = "synth-profile")]
    let _profile = crate::synthesis::profiling::span("stage.timbre");
    let features = match pitch_features {
        Some(pitch) => PreparedModelFeatures::Sv2 {
            pitch,
            timbre: TimbreNetwork::prepare(voice.model("timbre")?, voice.speaker, voice.retained_acoustic_noise_only)?
                .prepare_features(&phrase.notes, &phones)?,
        },
        None => PreparedModelFeatures::Sv1Local,
    };
    Ok(PreparedRenderAcoustics {
        family: voice.family,
        duration,
        pitch,
        timings: StageTimings {
            duration_ms,
            pitch_ms,
            timbre_ms: started.elapsed().as_secs_f64() * 1000.0,
            ..StageTimings::default()
        },
        prepared: PreparedAcoustics {
            phrase: prepared_phrase,
            phones,
            features,
            note_pitch,
        },
    })
}
