use std::sync::Arc;

use super::{PcmComponents, RenderResult, RenderStage, StageTimings};
use crate::synthesis::{
    audio::ChannelLayout,
    rendered::Waveform,
    score::{PreparedPhrase, SAMPLE_RATE},
    voice::{PreparedVoice, Result, VoiceError},
};

pub(super) fn synthesize(
    voice: &PreparedVoice,
    identity: Option<u64>,
    phrase: &PreparedPhrase,
    checkpoint: impl FnMut(RenderStage) -> Result<()>,
) -> Result<RenderResult> {
    synthesize_with(voice,identity,phrase,checkpoint,|v,i,p,c|super::render::synthesize_member(v,i,p,c))
}

pub(super) fn synthesize_with(
    voice:&PreparedVoice,identity:Option<u64>,phrase:&PreparedPhrase,
    mut checkpoint:impl FnMut(RenderStage)->Result<()>,
    render:impl Fn(&PreparedVoice,Option<u64>,&PreparedPhrase,&mut dyn FnMut(RenderStage)->Result<()>)->Result<RenderResult> + Sync,
)->Result<RenderResult> {
    let seating=phrase.unison.seating(&voice.speakers)?;
    let layout = if seating.speakers.len() > 1 { ChannelLayout::Stereo } else { ChannelLayout::Mono };
    let mut mixed = Mix { layout, ..Default::default() };
    let member_gains = crate::synthesis::unison::spatial::member_gains(&phrase.unison, &seating);
    let mut lead = None;
    let mut timings = StageTimings::default();
    let mut pitch=super::ensemble_pitch::EnsemblePitch::default();

    let normalization = (1.0 / seating.count as f32).sqrt();
    let member_phrases = crate::synthesis::unison::prepare_members(voice, phrase, &seating)?;
    let mut jobs = member_phrases.iter().enumerate().collect::<Vec<_>>();
    let results = super::parallel::map(&mut jobs, &mut checkpoint, |(index, member_phrase), progress| {
        let speaker = seating.speakers[seating.first + *index].map(|id| voice.speakers.get(id)
            .ok_or_else(|| VoiceError::new("Seating references an undeclared choir member"))).transpose()?;
        let selected = speaker.map(|speaker| voice.member(speaker)).transpose()?;
        #[cfg(feature="acoustic-diagnostic")]
        let _member_trace = crate::synthesis::stages::duration::diagnostic::member_scope(*index, speaker.map(|s| s.id));
        let member = selected.as_ref().unwrap_or(voice);
        let result = render(member, identity, member_phrase, &mut |stage| progress(stage))?;
        Ok((speaker.map(|s| s.id), speaker.map_or(0.0, |s| s.gain_db), result))
    })?;
    let mut speakers = Vec::with_capacity(results.len());
    let mut remaining = Vec::with_capacity(results.len().saturating_sub(1));
    for (index, (speaker, gain_db, result)) in results.into_iter().enumerate() {
        speakers.push(speaker);
        if seating.count>1 {pitch.add(&result.visuals.pitch)?;}
        mixed.add(
            &result.state.components,
            member_gains[index].map(|value| value * normalization * 10.0_f32.powf(gain_db / 20.0)),
        )?;
        timings.duration_ms += result.timings.duration_ms;
        timings.pitch_ms += result.timings.pitch_ms;
        timings.timbre_ms += result.timings.timbre_ms;
        timings.vocoder_ms += result.timings.vocoder_ms;
        timings.visuals_ms += result.timings.visuals_ms;

        if lead.is_none() {
            lead = Some(result);
        } else {
            remaining.push(result.state);
        }
    }
    let mut result = lead.ok_or_else(|| VoiceError::new("Choir produced no members"))?;
    if seating.count>1 {pitch.finish(&mut result.visuals.pitch);}
    result.state.ensemble = Some(Box::new(super::prepared::EnsembleSynthesis {
        speakers, first_components: result.state.components.clone(), remaining,
    }));
    result.state.components = mixed.finish()?;
    result.audio = result
        .state
        .components
        .publish(phrase.visible_begin_seconds, phrase.visible_end_seconds)?;
    result.visuals.waveform = Waveform::new(&result.audio);
    result.timings = timings;
    Ok(result)
}

struct Mix {
    layout: ChannelLayout,
    start: Option<i64>,
    primary: Vec<f32>,
    secondary: Vec<f32>,
}

impl Default for Mix {
    fn default() -> Self {
        Self { layout: ChannelLayout::Mono, start: None, primary: Vec::new(), secondary: Vec::new() }
    }
}

impl Mix {
    fn add(&mut self, pcm: &PcmComponents, gain: [f32; 2]) -> Result<()> {
        if gain.iter().any(|value| !value.is_finite()) || pcm.primary.len() != pcm.secondary.len() {
            return Err(VoiceError::new("Invalid choir member PCM or gain"));
        }
        let start = (pcm.start_seconds * f64::from(SAMPLE_RATE)).round() as i64;
        let old_start = self.start.unwrap_or(start);
        let first = old_start.min(start);
        let end = start
            .checked_add(i64::try_from(pcm.frames()).map_err(|_| overflow())?)
            .ok_or_else(overflow)?;
        let old_end = old_start
            .checked_add(i64::try_from(self.primary.len() / self.layout.channels()).map_err(|_| overflow())?)
            .ok_or_else(overflow)?;
        let count = usize::try_from(end.max(old_end).checked_sub(first).ok_or_else(overflow)?)
            .map_err(|_| overflow())?;
        let channels = self.layout.channels();
        let count = count.checked_mul(channels).ok_or_else(overflow)?;
        let prefix = usize::try_from(old_start - first).map_err(|_| overflow())? * channels;
        for destination in [&mut self.primary, &mut self.secondary] {
            let old_len = destination.len();
            destination
                .try_reserve(count.saturating_sub(old_len))
                .map_err(|_| overflow())?;
            destination.resize(count, 0.0);
            if prefix > 0 {
                destination.copy_within(..old_len, prefix);
                destination[..prefix].fill(0.0);
            }
        }
        let offset = usize::try_from(start - first).map_err(|_| overflow())?;
        for (destination, source) in [
            (&mut self.primary, &pcm.primary),
            (&mut self.secondary, &pcm.secondary),
        ] {
            for (chunk_index, chunk) in source.chunks(8192).enumerate() {
                crate::synthesis::execution::checkpoint()?;
                let source_channels = pcm.layout.channels();
                let begin = offset + chunk_index * 8192 / source_channels;
                for (frame, input) in chunk.chunks_exact(source_channels).enumerate() {
                    for channel in 0..channels {
                        let output = &mut destination[(begin + frame) * channels + channel];
                        *output += gain[channel] * input[channel.min(source_channels - 1)];
                        if !output.is_finite() {
                            return Err(VoiceError::new("Choir mix produced a nonfinite sample"));
                        }
                    }
                }
            }
        }
        self.start = Some(first);
        Ok(())
    }

    fn finish(self) -> Result<PcmComponents> {
        Ok(PcmComponents {
            start_seconds: self
                .start
                .ok_or_else(|| VoiceError::new("Empty choir mix"))?
                as f64
                / f64::from(SAMPLE_RATE),
            layout: self.layout,
            primary: Arc::from(self.primary),
            secondary: Arc::from(self.secondary),
        })
    }
}

fn overflow() -> VoiceError {
    VoiceError::new("Choir PCM timeline or allocation overflow")
}
