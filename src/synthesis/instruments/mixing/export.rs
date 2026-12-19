use super::{Mixer, Source, block};
use crate::synthesis::{
    audio::{AudioLayer, ChannelLayout, OutputGains, RenderedAudio},
    instruments::{native::room_stream::RoomStream, performance::Performance, runtime::Output},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

pub(crate) struct DryExport {
    pub track_id: u64,
    main: PathBuf,
    mic_names: Vec<String>,
    mic_gains: BTreeMap<String, [f32; 2]>,
    room: String,
    room_pack: Option<PathBuf>,
    accept_any_v4_signature: bool,
    sources: Vec<Source>,
    performance: Vec<Performance>,
}

impl Mixer {
    pub(crate) fn dry_exports(
        &self,
        outputs: &BTreeMap<u64, Output>,
        audible: &BTreeSet<u64>,
    ) -> Result<Vec<DryExport>, String> {
        let mut exports = Vec::new();
        for (&track_id, track) in &self.tracks {
            if !audible.contains(&track_id) || !track.spec.effects.enabled() {
                continue;
            }
            let mut sources = Vec::new();
            for reference in &track.spec.references {
                let output = outputs
                    .get(reference)
                    .filter(|output| output.source.complete)
                    .ok_or_else(|| {
                        format!(
                            "Instrument track {track_id} has no complete source for effects bypass"
                        )
                    })?;
                sources.push(output.source.clone());
            }
            exports.push(DryExport {
                track_id,
                main: track.spec.entry.main.clone(),
                mic_names: track.spec.mic_names.clone(),
                mic_gains: track.spec.mic_gains.clone(),
                room: track.spec.room.clone(),
                room_pack: track.spec.room_pack.clone(),
                accept_any_v4_signature: track.spec.accept_any_v4_signature,
                sources,
                performance: track.spec.performance.clone(),
            });
        }
        Ok(exports)
    }
}

impl DryExport {
    pub fn render(self) -> Result<Vec<AudioLayer>, String> {
        let Some(origin) = self.sources.iter().map(|source| source.origin).min() else {
            return Ok(Vec::new());
        };
        let end = self
            .sources
            .iter()
            .map(|source| source.origin + source.frames as i64)
            .max()
            .unwrap();
        let groups: Vec<_> = self
            .sources
            .iter()
            .map(|source| source.players.max(1))
            .collect();
        let mut microphones = RoomStream::new(
            &self.main,
            &self.mic_names,
            &self.room,
            self.room_pack.as_deref(),
            self.accept_any_v4_signature,
            &groups,
        )?;
        let layout = microphones.layout();
        let stop = AtomicBool::new(false);
        let mut layers = Vec::new();
        let mut emit = |at: usize, stems: Vec<Vec<f32>>| -> Result<(), String> {
            for (name, mut samples) in self.mic_names.iter().zip(stems) {
                let position = origin + at as i64;
                let skip = position.saturating_neg().max(0) as usize;
                samples.drain(..skip.min(samples.len()));
                if samples.is_empty() {
                    continue;
                }
                let start_frame = position.max(0);
                let frames = samples.len();
                let audio = RenderedAudio::new(
                    48_000,
                    start_frame as f64 / 48_000.0,
                    ChannelLayout::Mono,
                    samples,
                )
                .map_err(|error| error.to_string())?;
                layers.push(AudioLayer {
                    track_id: self.track_id,
                    audio: Arc::new(audio),
                    start_frame,
                    source_start: 0,
                    frames,
                    gains: [1.0; 2],
                    mic_gains: Some(Arc::new(OutputGains::new(
                        self.mic_gains.get(name).copied().unwrap_or([0.0; 2]),
                    ))),
                });
            }
            Ok(())
        };
        let mut cursor = origin;
        while cursor < end {
            let frames = (end - cursor).min(4096) as usize;
            let block = block::mix(
                &self.sources,
                &self.performance,
                &layout,
                microphones.spatial(),
                cursor,
                frames,
            );
            microphones.feed(&block, frames, false, &stop, &mut emit)?;
            cursor += frames as i64;
        }
        microphones.feed(
            &vec![Vec::new(); layout.len().max(1)],
            0,
            true,
            &stop,
            &mut emit,
        )?;
        Ok(layers)
    }
}
