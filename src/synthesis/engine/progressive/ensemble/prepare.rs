use super::{EnsembleRender, Member};
use crate::synthesis::{
    audio::ChannelLayout,
    engine::{
        self, RenderStage,
        ensemble_pitch::EnsemblePitch,
        models,
        progressive::{PcmStore, PreparedRender, SingleRender},
    },
    plan::OwnerInput,
    render_cache::CompletedOwner,
    score::{PreparedPhrase, SAMPLE_RATE},
    voice::{PreparedVoice, Result, VoiceError},
};

pub(in crate::synthesis::engine) fn prepare(
    voice: &PreparedVoice,
    identity: Option<u64>,
    phrase: &PreparedPhrase,
    reuse: Option<(&OwnerInput, Option<&CompletedOwner>)>,
    checkpoint: impl FnMut(RenderStage) -> Result<()>,
) -> Result<PreparedRender> {
    let seating = phrase.unison.seating(&voice.speakers)?;
    let mut phrases = crate::synthesis::unison::prepare_members(voice, phrase, &seating)?
        .into_iter()
        .enumerate()
        .collect::<Vec<_>>();
    let speakers = seating.speakers[seating.first..seating.first + seating.count]
        .iter()
        .map(|index| {
            index
                .map(|index| {
                    voice.speakers.get(index).ok_or_else(|| {
                        VoiceError::new("Seating references an undeclared choir member")
                    })
                })
                .transpose()
        })
        .collect::<Result<Vec<_>>>()?;
    let previous = reuse.and_then(|(_, base)| base).and_then(|base| {
        let state = base.clip.state.as_deref()?;
        let ensemble = state.ensemble.as_deref()?;
        (ensemble.speakers
            == speakers
                .iter()
                .map(|speaker| speaker.map(|s| s.id))
                .collect::<Vec<_>>())
        .then_some((base.input.as_ref(), state, ensemble))
    });
    let normalization = (1.0 / seating.count as f32).sqrt();
    let member_gains = crate::synthesis::unison::spatial::member_gains(&phrase.unison, &seating);
    let members = engine::parallel::map(&mut phrases, checkpoint, |(index, phrase), progress| {
        let speaker = speakers[*index];
        let selected = speaker.map(|speaker| voice.member(speaker)).transpose()?;
        let member_voice = selected.as_ref().unwrap_or(voice);
        let render = if let Some((input, _)) = reuse {
            let base = previous.and_then(|(input, owner, ensemble)| {
                ensemble
                    .member(owner, *index)
                    .map(|(state, pcm)| (input, state, pcm))
            });
            super::super::prepare::single(member_voice, identity, input, phrase, base, progress)?
        } else {
            let acoustic = engine::prepare_acoustics(member_voice, identity, phrase, progress)?;
            let pitch = models::pitch_track(
                member_voice,
                &acoustic.prepared.phrase,
                acoustic.pitch.clone(),
            )?;
            let pcm = PcmStore::new(
                phrase.start_seconds,
                super::super::prepare::sample_count(&acoustic)?,
            )?;
            SingleRender {
                acoustic,
                pcm,
                pitch,
                timbre_frames: Default::default(),
            }
        };
        Ok(Member {
            render,
            speaker: speaker.map(|speaker| speaker.id),
            gain: member_gains[*index].map(|value| value * normalization
                * 10.0_f32.powf(speaker.map_or(0.0, |speaker| speaker.gain_db) / 20.0)),
        })
    })?;
    let first = members
        .iter()
        .map(|member| member.render.model_samples().start)
        .min()
        .ok_or_else(|| VoiceError::new("Ensemble produced no members"))?;
    let end = members
        .iter()
        .map(|member| member.render.model_samples().end)
        .max()
        .unwrap();
    let samples =
        usize::try_from(end - first).map_err(|_| VoiceError::new("Ensemble PCM clock overflow"))?;
    let layout = if seating.speakers.len() > 1 { ChannelLayout::Stereo } else { ChannelLayout::Mono };
    let mut pcm = PcmStore::new_layout(first as f64 / f64::from(SAMPLE_RATE), samples, layout)?;
    if previous.is_some() {
        pcm.mix_ready(
            &members
                .iter()
                .map(|member| (&member.render.pcm, member.gain))
                .collect::<Vec<_>>(),
            first..end,
        )?;
    }
    let mut pitch = members[0].render.pitch.clone();
    if members.len() > 1 {
        let mut combined = EnsemblePitch::default();
        for member in &members {
            combined.add(&member.render.pitch)?;
        }
        combined.finish(&mut pitch);
    }
    Ok(PreparedRender::Ensemble(Box::new(EnsembleRender {
        members,
        pcm,
        pitch,
    })))
}
