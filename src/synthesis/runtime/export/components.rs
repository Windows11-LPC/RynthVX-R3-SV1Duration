use super::{format::AudioPart, sources::ExportSources};
use crate::synthesis::{
    audio::{AudioLayer, ChannelLayout, RenderedAudio},
    effects::{Configuration, voice::VoiceProcessor},
    render_cache::PublishedOwner,
    runtime::{
        effects::export_tail,
        mixer::{self, live::spans::ReadySpans},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Default)]
pub(super) struct PartSources {
    pub owners: Vec<PublishedOwner>,
    pub recordings: Vec<AudioLayer>,
}

pub(super) struct Components {
    primary: PartSources,
    aspiration: PartSources,
}

impl Components {
    pub fn prepare(sources: &ExportSources, solo: &BTreeSet<u64>) -> Result<Self, String> {
        let mut components = Self {
            primary: PartSources::default(),
            aspiration: PartSources::default(),
        };
        // Non-vocal audio belongs to the primary output. Silent copies retain
        // the same timeline length in the aspiration output.
        for layer in &sources.recordings {
            components.primary.recordings.push(layer.clone());
            let mut silent = layer.clone();
            silent.gains = [0.0; 2];
            components.aspiration.recordings.push(silent);
        }
        let mut effects = BTreeMap::<u64, Vec<&PublishedOwner>>::new();
        for owner in &sources.owners {
            if mixer::has_effects(&owner.controls.mixer) {
                if !owner.controls.reference_muted
                    && mixer::morph_gains(&owner.controls.mixer, solo).is_some()
                {
                    effects
                        .entry(owner.controls.track_id)
                        .or_default()
                        .push(owner);
                }
            } else {
                for (index, part) in [&mut components.primary, &mut components.aspiration]
                    .into_iter()
                    .enumerate()
                {
                    let samples = (0..owner.audio.frames())
                        .flat_map(|frame| {
                            let component = owner.audio.voice_sample(frame)[index];
                            component.into_iter().take(owner.audio.layout().channels())
                        })
                        .collect();
                    let mut split = owner.clone();
                    split.audio = Arc::new(
                        RenderedAudio::new(
                            owner.audio.sample_rate(),
                            owner.audio.start_seconds(),
                            owner.audio.layout(),
                            samples,
                        )
                        .map_err(|error| error.to_string())?,
                    );
                    part.owners.push(split);
                }
            }
        }
        for (track, owners) in effects {
            components.process_effects(track, &owners)?;
        }
        Ok(components)
    }

    pub fn sources(&self, part: AudioPart) -> &PartSources {
        match part {
            AudioPart::Primary => &self.primary,
            AudioPart::Aspiration => &self.aspiration,
            AudioPart::Combined => unreachable!("combined output uses the original sources"),
        }
    }

    fn process_effects(&mut self, track: u64, owners: &[&PublishedOwner]) -> Result<(), String> {
        let mixer = &owners[0].controls.mixer;
        let configuration = Configuration::read(&mixer["fxParams"])?;
        let mut inputs = Vec::new();
        let mut first = usize::MAX;
        let mut last = 0;
        for owner in owners {
            let range = mixer::morph_range(owner.coverage)?;
            if range.is_empty() {
                continue;
            }
            first = first.min(range.start);
            last = last.max(range.end);
            let mut input = ReadySpans::default();
            input.insert_audio(Arc::clone(&owner.audio), &range)?;
            inputs.push(input);
        }
        if first == usize::MAX {
            return Ok(());
        }
        let end = last
            .checked_add(export_tail(&configuration))
            .ok_or("Effect export length overflow")?;
        let layout = if owners.iter().any(|owner| owner.audio.layout() == ChannelLayout::Stereo) {
            ChannelLayout::Stereo
        } else {
            ChannelLayout::Mono
        };
        let gains = mixer::export_gains(mixer, layout, false)?;
        let mut processor = VoiceProcessor::new(&configuration);
        let mut cursor = first;
        while cursor < end {
            let count = (end - cursor).min(4096);
            let range = cursor..cursor + count;
            let mut primary = vec![[0.0; 4]; count];
            let mut aspiration = vec![[0.0; 4]; count];
            for input in &inputs {
                input.mix_stems(&range, &mut primary, &mut aspiration, layout);
            }
            // Prepare both branches together: their compressor thresholds share
            // input-level information even when only one output is requested.
            processor.process_encoded(&mut primary, &mut aspiration);
            let mut primary_pcm = Vec::with_capacity(count * 2);
            let mut aspiration_pcm = Vec::with_capacity(count * 2);
            for (p, a) in primary.into_iter().zip(aspiration) {
                primary_pcm.extend(processor.decode(p, [0.0; 4]));
                aspiration_pcm.extend(processor.decode([0.0; 4], a));
            }
            for (part, samples) in [
                (&mut self.primary, primary_pcm),
                (&mut self.aspiration, aspiration_pcm),
            ] {
                let audio = RenderedAudio::new(
                    48_000,
                    cursor as f64 / 48_000.0,
                    ChannelLayout::Stereo,
                    samples,
                )
                .map_err(|error| error.to_string())?;
                part.recordings.push(AudioLayer {
                    track_id: track,
                    audio: Arc::new(audio),
                    start_frame: cursor as i64,
                    source_start: 0,
                    frames: count,
                    gains,
                    mic_gains: None,
                });
            }
            cursor += count;
        }
        Ok(())
    }
}
