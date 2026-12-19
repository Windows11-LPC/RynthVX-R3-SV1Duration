use super::{
    Event,
    state::{WorkState, equivalent_owners},
};
use crate::synthesis::{
    audio::RenderedAudio,
    disk_cache::{self, vocal::VocalCacheHit},
    engine::progressive::PreparedRender,
    plan::{OwnerId, OwnerInput},
    render_cache::{Completion, RenderJob},
    rendered::{PhonemeSnapshot, PitchTrack, RenderVisuals, RenderedClip, VisualPatch, Waveform},
    runtime::events::Events,
    score::SAMPLE_RATE,
    voice::Result,
};
use std::{ops::Range, sync::Arc};

pub(super) enum DiskLookup {
    /// Full audio + visuals restored from disk; job already completed and published.
    FullHit,
    /// Needs synthesis (either cache miss or pitch/phonemes pre-populated from disk).
    Continue(Option<u64>),
}

/// Checks disk cache for `job`. On full hit publishes completion immediately; on Pitch-only hit
/// publishes phonemes + pitch visuals upfront before synthesis proceeds.
pub(super) fn try_load_disk_cache(
    state: &mut WorkState<'_, '_>,
    events: &Events,
    job: &RenderJob,
    voice_tag: Option<&str>,
) -> DiskLookup {
    let key = disk_cache::vocal::cache_key(voice_tag, &job.request.input);
    let Some(cache_key) = key else {
        events.diagnostics.cache_lookup(job.request.owner, "No stable cache identity");
        return DiskLookup::Continue(None);
    };
    match disk_cache::vocal::load(cache_key, &job.request.input.notes) {
        Some(VocalCacheHit::Full(clip)) => {
            events.diagnostics.cache_lookup(job.request.owner, "Audio and visuals restored");
            let mirrors = equivalent_owners(&state.cache, job.request.owner);
            let phones = clip.visuals.phonemes.clone();
            match state.cache.finish(job, Ok(clip)) {
                Completion::Published => {
                    for mirror in mirrors {
                        let _ = events.send(Event::Phonemes {
                            revision: state.revision,
                            owner: mirror,
                            snapshot: PhonemeSnapshot {
                                input: Arc::clone(&job.request.input),
                                phones: phones.clone(),
                            },
                        });
                    }
                    state.rebuild_source = true;
                }
                Completion::Failed(error) => {
                    state.rebuild_source = true;
                    let _ = events.send(Event::Error {
                        revision: Some(state.revision),
                        error: format!("Note group synthesis failed: {error}"),
                    });
                }
                Completion::Discarded => {}
            }
            DiskLookup::FullHit
        }
        Some(VocalCacheHit::Pitch {
            pitch,
            phonemes,
            waveform,
        }) => {
            events.diagnostics.cache_lookup(job.request.owner, "Visuals restored; audio requires synthesis");
            let mirrors = equivalent_owners(&state.cache, job.request.owner);
            let range = job.request.input.publication_range();
            let visuals = Arc::new(RenderVisuals {
                pitch,
                waveform: *waveform,
                phonemes: phonemes.clone(),
            });
            let mut patches = Vec::with_capacity(mirrors.len());
            for mirror in mirrors {
                let _ = events.send(Event::Phonemes {
                    revision: state.revision,
                    owner: mirror,
                    snapshot: PhonemeSnapshot {
                        input: Arc::clone(&job.request.input),
                        phones: phonemes.clone(),
                    },
                });
                patches.push((
                    mirror,
                    VisualPatch {
                        input: Arc::clone(&job.request.input),
                        range: range.clone(),
                        data: Some(Arc::clone(&visuals)),
                        highlight: false,
                        audio_ready: false,
                    },
                ));
            }
            if !patches.is_empty() {
                let _ = events.send(Event::VisualPatches {
                    revision: state.revision,
                    patches,
                });
            }
            DiskLookup::Continue(Some(cache_key))
        }
        None => {
            events.diagnostics.cache_lookup(job.request.owner, "Miss or cache disabled");
            DiskLookup::Continue(Some(cache_key))
        }
    }
}

pub(super) fn persist_disk_cache(key: Option<u64>, input: &OwnerInput, clip: &RenderedClip) {
    if let Some(cache_key) = key {
        disk_cache::vocal::enqueue_write(cache_key, input, clip);
    }
}

pub(super) struct SessionVisuals {
    input: Arc<OwnerInput>,
    pitch: PitchTrack,
    phonemes:crate::synthesis::rendered::PhonemeTrack,
    patches: Vec<VisualPatch>,
    bounds: Range<i64>,
}

impl SessionVisuals {
    pub fn new(prepared: &PreparedRender, input: Arc<OwnerInput>) -> Result<Self> {
        let mut visuals = Self {
            pitch: prepared.pitch_track()?,
            phonemes:prepared.phoneme_track(),
            bounds: input.publication_range(),
            input,
            patches: Vec::new(),
        };

        let model = prepared.model_samples();
        let rate = f64::from(SAMPLE_RATE);
        let start = visuals.input.tempo.position_at(model.start as f64 / rate).0;
        let end = visuals.input.tempo.position_at(model.end as f64 / rate).0;
        let visible = visuals.bounds.clone();
        if let Some(range) = visuals.clip(visible.start..start) {
            visuals.patches.push(VisualPatch {
                input: Arc::clone(&visuals.input),
                range,
                data: None,
                highlight: false,
                audio_ready: true,
            });
        }
        // Publish Stage 1 pitch/phonemes right away while keeping audio_ready=false
        // so white lines appear before Stage 2 vocoder PCM arrives without clearing the loader.
        if let Some(range) = visuals.clip(start..end) {
            let waveform = Waveform::from_pitch_mask(
                SAMPLE_RATE,
                (model.start as f64 / rate).max(0.0),
                (model.end as f64 / rate).max(0.0),
                visuals.pitch.frame_seconds,
                Vec::new(),
            );
            visuals.patches.push(VisualPatch {
                input: Arc::clone(&visuals.input),
                range,
                data: Some(Arc::new(RenderVisuals {
                    phonemes: visuals.phonemes.clone(),
                    pitch: visuals.pitch.clone(),
                    waveform,
                })),
                highlight: false,
                audio_ready: false,
            });
        }
        if let Some(range) = visuals.clip(end..visible.end) {
            visuals.patches.push(VisualPatch {
                input: Arc::clone(&visuals.input),
                range,
                data: None,
                highlight: false,
                audio_ready: true,
            });
        }
        Ok(visuals)
    }

    pub fn audio(&mut self, audio: &RenderedAudio, highlight: bool) -> Option<VisualPatch> {
        let start = self.input.tempo.position_at(audio.start_seconds()).0;
        let end = self.input.tempo.position_at(audio.end_seconds()).0;
        let range = self.clip(start..end)?;
        let patch = VisualPatch {
            input: Arc::clone(&self.input),
            range,
            data: Some(Arc::new(RenderVisuals {
                phonemes:self.phonemes.clone(),
                pitch: self.pitch.clone(),
                waveform: Waveform::new(audio),
            })),
            highlight,
            audio_ready: true,
        };
        self.store(patch.clone());
        Some(patch)
    }

    pub fn snapshot(&self) -> Vec<VisualPatch> {
        self.patches
            .iter()
            .cloned()
            .map(|mut patch| {
                patch.highlight = false;
                patch
            })
            .collect()
    }

    fn clip(&self, range: Range<i64>) -> Option<Range<i64>> {
        let visible = &self.bounds;
        let clipped = range.start.max(visible.start)..range.end.min(visible.end);
        (!clipped.is_empty()).then_some(clipped)
    }

    fn store(&mut self, patch: VisualPatch) {
        let start = patch.range.start;
        let end = patch.range.end;
        let first = self.patches.partition_point(|previous| previous.range.end <= start);
        let last = self.patches.partition_point(|previous| previous.range.start < end);
        let covered = &self.patches[first..last];
        let left = covered.first().filter(|previous| previous.range.start < start).map(|previous| {
            let mut previous = previous.clone();
            previous.range.end = start;
            previous
        });
        let right = covered.last().filter(|previous| previous.range.end > end).map(|previous| {
            let mut previous = previous.clone();
            previous.range.start = end;
            previous
        });
        self.patches.splice(first..last, [left, Some(patch), right].into_iter().flatten());
    }
}

pub(super) fn publish(
    events: &Events,
    cache: &crate::synthesis::render_cache::RenderCache,
    revision: u64,
    owner: OwnerId,
    patches: Vec<VisualPatch>,
) {
    if patches.is_empty() {
        return;
    }
    let mut mirrored = Vec::new();
    for mirror in equivalent_owners(cache, owner) {
        mirrored.extend(patches.iter().cloned().map(|patch| (mirror, patch)));
    }
    if !mirrored.is_empty() {
        let _ = events.send(Event::VisualPatches {
            revision,
            patches: mirrored,
        });
    }
}
