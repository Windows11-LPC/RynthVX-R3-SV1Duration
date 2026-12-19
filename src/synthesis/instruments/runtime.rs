use super::{Catalog, Entry, InstrumentSettings, WaveformSource, backend};
use crate::model::Project;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
};

pub struct Output {
    pub track: u64,
    pub source: super::mixing::Source,
    pub pitch: Vec<f32>,
    /// Exact assembled MIDI per voice/player, before display weighting.
    pub member_pitch: Vec<Vec<f32>>,
    pub pitch_notes: Vec<Vec<super::pitch::DisplayNote>>,
    pub origin: f64,
    pub controls: BTreeMap<u64, super::EffectiveNote>,
}
struct Request {
    hash: u64,
    pitch_preview: bool,
    entry: Entry,
    notes: Vec<Value>,
    raw_notes: Vec<Value>,
    /// Per-model-frame tone-shift ratio (empty: none).
    tone: Vec<f32>,
    ambient: u32,
    players: usize,
    offset: i64,
    session: Option<Box<WorkerSession>>,
    waveform: Result<Option<WaveFile>, String>,
    /// Render-cache key: the inputs without per-session note ids.
    key: u64,
    note_ids: Vec<u64>,
    /// A disk-cached render to load instead of rendering.
    cached: Option<std::path::PathBuf>,
    previous: Option<Arc<PreviousGroup>>,
    block_cache: Arc<std::sync::Mutex<super::stitch::BlockCache>>,
    /// Bounded stream working set in control frames times players.
    weight: usize,
}

#[derive(Clone)]
struct PreviousGroup {
    entry: Entry,
    selection: crate::model::InstrumentSelection,
    identity: String,
    offset: i64,
    ambient: u32,
    players: usize,
    frames: usize,
    waveform: Option<std::path::PathBuf>,
    zero_gru_weights: bool,
    trill_vibrato: bool,
    local_performance: bool,
    raw_notes: Vec<Value>,
    tone: Vec<f32>,
    prepared: Option<Arc<backend::PreparedGroup>>,
    block_hashes: Vec<u64>,
    source: super::mixing::Source,
    pitch: Vec<f32>,
    member_pitch: Vec<Vec<f32>>,
}

struct WorkerSession {
    stream: backend::EnsembleStream,
    prepared: Arc<backend::PreparedGroup>,
    raw_notes: Vec<Value>,
    tone: Vec<f32>,
    block_hashes: Vec<u64>,
    splice: Option<SpliceState>,
}

struct SpliceState {
    eval_begin_sample: usize,
    splice_in_frame: usize,
    splice_out_frame: Option<usize>,
    splice_out_end_sample: Option<usize>,
    left_len: usize,
    right_start_sample: usize,
    right_len: usize,
    fade_samples: usize,
    width: usize,
    prev_left: Vec<f32>,
    new_left: Vec<f32>,
    left_done: bool,
    prev_right: Vec<f32>,
    new_right: Vec<f32>,
    right_done: bool,
    left_pitch_hz: Option<f32>,
    right_pitch_hz: Option<f32>,
    suffix_chunks: Vec<Arc<[f32]>>,
    emitted_global: usize,
}

#[derive(Clone, serde::Serialize)]
pub(super) struct WaveFile {
    path: std::path::PathBuf,
    length: u64,
    modified: std::time::SystemTime,
}

impl WaveFile {
    pub(super) fn read(path: std::path::PathBuf) -> Result<Self, String> {
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dnni")) {
            return Err("Select a DNNI waveform file".into());
        }
        let metadata = std::fs::metadata(&path).map_err(|e| e.to_string())?;
        if !metadata.is_file() {
            return Err("Select a DNNI waveform file".into());
        }
        Ok(Self { path, length: metadata.len(), modified: metadata.modified().map_err(|e| e.to_string())?,
        })
    }
}
/// Group renders allowed at once: about one per eight hardware threads, up to three, since
/// each render already spreads its large kernels over every core.
/// Streaming buffers are bounded independently of phrase length.
const STREAM_WORKING_FRAMES: usize = 4096;
const WEIGHT_BUDGET: usize = STREAM_WORKING_FRAMES * 3;
const HOP_SAMPLES: usize = 240;

struct CompletedSnapshot {
    raw_notes: Vec<Value>,
    tone: Vec<f32>,
    prepared: Option<Arc<backend::PreparedGroup>>,
    block_hashes: Vec<u64>,
    entry: Entry,
    waveform: Option<std::path::PathBuf>,
    ambient: u32,
    players: usize,
    offset: i64,
    frames: usize,
}

enum Update {
    PitchPreview {
        frames: usize,
        controls: Vec<super::EffectiveNote>,
        member_pitch: Vec<Vec<f32>>,
    },
    CachedPitch {
        frames: usize,
        players: usize,
        controls: Vec<super::EffectiveNote>,
        pitch: Vec<f32>,
        member_pitch: Vec<Vec<f32>>,
    },
    Prepared {
        frames: usize,
        players: usize,
        controls: Vec<super::EffectiveNote>,
    },
    PreparedPartial {
        frames: usize,
        players: usize,
        controls: Vec<super::EffectiveNote>,
        splice_in_sample: usize,
        splice_out_end_sample: Option<usize>,
        prefix_chunks: Vec<Arc<[f32]>>,
        prefix_pitch: Vec<f32>,
        prefix_member_pitch: Vec<Vec<f32>>,
        suffix_pitch_start: usize,
        suffix_pitch: Vec<f32>,
        suffix_member_pitch: Vec<Vec<f32>>,
    },
    Unchanged {
        controls: Vec<super::EffectiveNote>,
        snapshot: Option<CompletedSnapshot>,
    },
    Pitch {
        member: usize,
        at: usize,
        values: Vec<f32>,
    },
    Source(usize, Arc<[f32]>),
    Yield(Request),
    Complete {
        persist: bool,
        snapshot: Option<CompletedSnapshot>,
    },
}
struct Job {
    hash: u64,
    pitch_preview: bool,
    weight: usize,
    key: u64,
    note_ids: Vec<u64>,
    cancel: Arc<AtomicBool>,
    yield_now: Arc<AtomicBool>,
    awaiting_prepare: bool,
    preserve_pitch: bool,
    rx: Receiver<Result<Update, String>>,
}
struct Scan {
    rx: Receiver<Result<Catalog, String>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub struct Instruments {
    pub catalog: Catalog,
    pub scan_error: Option<String>,
    pub errors: BTreeMap<u64, String>,
    pub outputs: BTreeMap<u64, Output>,
    pub mixer: super::mixing::Mixer,
    mix_errors: BTreeMap<u64,String>,
    settings: InstrumentSettings,
    zero_gru_weights: bool,
    hashes: BTreeMap<u64, u64>,
    /// Groups whose current input has pitch prediction but still needs PCM.
    previewed: std::collections::BTreeSet<u64>,
    requests: BTreeMap<u64, Request>,
    scan: Option<Scan>,
    scan_started: bool,
    sync_needed: bool,
    jobs: BTreeMap<u64, Job>,
    previous: BTreeMap<u64, Arc<PreviousGroup>>,
    pub pending: BTreeMap<u64, std::ops::Range<usize>>,
    cache: super::render_cache::RenderCache,
    block_cache: Arc<std::sync::Mutex<super::stitch::BlockCache>>,
}

impl Instruments {
    pub(crate) fn pitch_preview_pending(&self) -> bool {
        self.requests.values().any(|request| request.pitch_preview)
            || self.jobs.values().any(|job| job.pitch_preview)
    }
    pub fn waveform_override_path(
        &self,
        source: Option<&WaveformSource>,
    ) -> Result<Option<std::path::PathBuf>, String> {
        match source {
            Some(WaveformSource::File(path)) => Ok(Some(path.clone())),
            Some(WaveformSource::Instrument(selection)) => self.entry(selection)
                .map(|entry| Some(entry.main.clone()))
                .ok_or_else(|| "Instrument is not installed or selected".into()),
            None => Ok(None),
        }
    }

    fn waveform_source(&self) -> Result<Option<WaveFile>, String> {
        if !self.settings.waveform_override_enabled {
            return Ok(None);
        }
        let path = self.waveform_override_path(self.settings.waveform_override.as_ref())?
            .ok_or("Select a waveform override source")?;
        WaveFile::read(path).map(Some)
    }

    pub fn deferred(settings: InstrumentSettings) -> Self {
        Self {
            settings,
            ..Default::default()
        }
    }
    pub fn ensure_scan(&mut self, ctx: &eframe::egui::Context) {
        if !self.scan_started {
            self.rescan(ctx);
        }
    }
    pub fn new(settings: InstrumentSettings, ctx: &eframe::egui::Context) -> Self {
        let mut s = Self {
            settings,
            ..Default::default()
        };
        s.rescan(ctx);
        s
    }
    pub fn entry(&self, selection: &crate::model::InstrumentSelection) -> Option<&Entry> {
        self.catalog
            .entries
            .iter()
            .find(|e| e.selection == *selection)
    }
    pub fn for_track(&self, track: &crate::model::Track) -> Option<&Entry> {
        self.catalog
            .for_track(track)
    }

    pub fn requested_selection(&self, track: &crate::model::Track,
    ) -> Option<crate::model::InstrumentSelection> {
        if let Some(selection) = &track.instrument.as_ref()?.selection {
            return Some(selection.clone());
        }
        let name = track.main_ref.database.get("name")?.as_str()?;
        let revision = track.main_ref.database.get("version")?.as_str()?.parse().ok()?;
        let mut ids = self.catalog.entries.iter().filter(|entry| entry.name == name)
            .map(|entry| &entry.selection.database_id);
        let database_id = ids.next()?;
        ids.all(|id| id == database_id).then(|| crate::model::InstrumentSelection {
            database_id: database_id.clone(), revision,
        })
    }

    fn load_error(&self, selection: &crate::model::InstrumentSelection) -> Option<String> {
        let mut errors: Vec<_> = self.catalog.unavailable.iter()
            .filter(|failure| &failure.selection == selection)
            .flat_map(|failure| failure.errors.iter().map(String::as_str))
            .collect();
        errors.sort_unstable();
        errors.dedup();
        (!errors.is_empty()).then(|| errors.join("\n"))
    }
    pub fn is_scanning(&self) -> bool {
        self.scan.is_some()
    }
    pub fn busy(&self) -> bool {
        !self.jobs.is_empty() || !self.requests.is_empty() || self.mixer.busy()
    }
    pub fn ready(&self) -> bool {
        !self.busy() && self.pending.is_empty() && self.errors.is_empty()
    }
    pub fn reference_busy(&self, id: u64) -> bool {
        self.requests.contains_key(&id) || self.jobs.contains_key(&id) || self.mixer.reference_busy(id)
    }
    pub fn reset(&mut self) {
        self.sync_needed = true;
        self.jobs.clear();
        self.requests.clear();
        self.hashes.clear();
        self.previewed.clear();
        self.outputs.clear();
        self.previous.clear();
        if let Ok(mut guard) = self.block_cache.lock() {
            *guard = super::stitch::BlockCache::default();
        }
        self.errors.clear();
        self.mix_errors.clear();
        self.pending.clear();
        self.mixer.clear();
    }
    pub fn retry_errors(&mut self) {
        self.sync_needed = true;
        for id in self.errors.keys() {
            self.hashes.remove(id);
        }
        self.errors.clear();
    }
    pub fn rescan(&mut self, ctx: &eframe::egui::Context) {
        self.scan = None;
        self.scan_started = true;
        self.reset();
        self.catalog = Catalog::default();
        self.scan_error = None;
        let settings = self.settings.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        thread::spawn(move || {
            let _ = tx.send(backend::scan(&settings, stop));
            ctx.request_repaint();
        });
        self.scan = Some(Scan { rx, cancel });
    }
    pub fn configure(&mut self, settings: InstrumentSettings, ctx: &eframe::egui::Context) {
        let scan = settings.sources != self.settings.sources
            || settings.accept_any_v4_signature != self.settings.accept_any_v4_signature;
        let waveform = settings.waveform_override_enabled != self.settings.waveform_override_enabled
            || settings.waveform_override != self.settings.waveform_override;
        let performance = settings.local_performance != self.settings.local_performance;
        if settings != self.settings {
            self.settings = settings;
            if scan {
                self.rescan(ctx);
            } else if waveform || performance {
                self.reset();
            }
        }
    }
    pub fn poll(&mut self, ctx: &eframe::egui::Context, playhead: i64) -> bool {
        let mut changed = false;
        if let Some(result) = self.scan.as_ref().and_then(|r| match r.rx.try_recv() {
            Ok(v) => Some(v),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Instrument scanner stopped".into())),
            _ => None,
        }) {
            self.scan = None;
            self.sync_needed = true;
            match result {
                Ok(c) => self.catalog = c,
                Err(e) => self.scan_error = Some(e),
            };
            changed = true;
        }
        let active: Vec<u64> = self.jobs.keys().copied().collect();
        for reference in active {
            while let Some(result) = self.jobs.get(&reference).and_then(|j| match j.rx.try_recv() {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Instrument renderer stopped".into()))
                }
                _ => None,
            }) {
                let current = self.jobs.get(&reference).is_some_and(|job| self.hashes.get(&reference) == Some(&job.hash));
                if current {
                    match result {
                        Ok(Update::PitchPreview { frames, controls, member_pitch }) => {
                            if let Some(output) = self.outputs.get_mut(&reference) {
                                output.source.control_frames = frames;
                                output.pitch = member_pitch.first().map(|values| values.iter().map(|&midi| super::pitch::hz(midi)).collect()).unwrap_or_default();
                                output.member_pitch = member_pitch;
                                output.controls = controls.into_iter().map(|c| (c.id, c)).collect();
                            }
                            self.pending.remove(&reference);
                            self.errors.remove(&reference);
                            self.jobs.remove(&reference);
                        }
                        Ok(Update::CachedPitch {
                            frames,
                            players,
                            controls,
                            pitch,
                            member_pitch,
                        }) => {
                            if let Some(job) = self.jobs.get_mut(&reference) {
                                job.preserve_pitch = true;
                            }
                            if let Some(output) = self.outputs.get_mut(&reference) {
                                output.source.players = players;
                                output.source.control_frames = frames;
                                output.pitch = pitch;
                                output.member_pitch = member_pitch;
                                output.controls = controls.into_iter().map(|c| (c.id, c)).collect();
                            }
                        }
                        Ok(Update::Prepared {
                            frames,
                            players,
                            controls,
                        }) => {
                            let preserve_pitch = self
                                .jobs
                                .get_mut(&reference)
                                .is_some_and(|job| {
                                    job.awaiting_prepare = false;
                                    std::mem::take(&mut job.preserve_pitch)
                                });
                            if let Some(output) = self.outputs.get_mut(&reference) {
                                let track_id = output.track;
                                let expected_end = output.source.origin + (frames * HOP_SAMPLES) as i64;
                                output.source.expected_end = expected_end;
                                output.source.frames = 0;
                                output.source.complete = false;
                                output.source.players = players;
                                output.source.chunks.clear();
                                output.source.control_frames = frames;
                                if !preserve_pitch
                                    || output.pitch.len() != frames
                                    || output.member_pitch.len() != players
                                {
                                    output.pitch = vec![0.0; frames];
                                    output.member_pitch = vec![vec![f32::NAN; frames]; players];
                                }
                                output.controls = controls.into_iter().map(|c| (c.id, c)).collect();
                                let full_pending = output.source.origin.max(0) as usize..expected_end.max(0) as usize;
                                self.pending.insert(reference, full_pending.clone());
                                self.mixer.invalidate_track(track_id, Some(full_pending));
                            }
                        }
                        Ok(Update::PreparedPartial {
                            frames,
                            players,
                            controls,
                            splice_in_sample,
                            splice_out_end_sample,
                            prefix_chunks,
                            prefix_pitch,
                            prefix_member_pitch,
                            suffix_pitch_start,
                            suffix_pitch,
                            suffix_member_pitch,
                        }) => {
                            if let Some(job) = self.jobs.get_mut(&reference) {
                                job.awaiting_prepare = false;
                            }
                            if let Some(output) = self.outputs.get_mut(&reference) {
                                let track_id = output.track;
                                let origin = output.source.origin;
                                let expected_end = origin + (frames * HOP_SAMPLES) as i64;
                                output.source.expected_end = expected_end;
                                output.source.frames = splice_in_sample;
                                output.source.complete = false;
                                output.source.players = players;
                                output.source.chunks = prefix_chunks;
                                output.source.control_frames = frames;
                                output.pitch = vec![0.0; frames];
                                let p_len = prefix_pitch.len().min(frames);
                                output.pitch[..p_len].copy_from_slice(&prefix_pitch[..p_len]);
                                if !suffix_pitch.is_empty() && suffix_pitch_start + suffix_pitch.len() <= frames {
                                    output.pitch[suffix_pitch_start..suffix_pitch_start + suffix_pitch.len()]
                                        .copy_from_slice(&suffix_pitch);
                                }
                                output.member_pitch = vec![vec![f32::NAN; frames]; prefix_member_pitch.len().max(suffix_member_pitch.len()).max(players)];
                                for (m, dst) in output.member_pitch.iter_mut().enumerate() {
                                    if let Some(src) = prefix_member_pitch.get(m) {
                                        let len = src.len().min(frames);
                                        dst[..len].copy_from_slice(&src[..len]);
                                    }
                                    if let Some(src) = suffix_member_pitch.get(m)
                                        && !src.is_empty()
                                        && suffix_pitch_start + src.len() <= frames
                                    {
                                        dst[suffix_pitch_start..suffix_pitch_start + src.len()]
                                            .copy_from_slice(src);
                                    }
                                }
                                output.controls = controls.into_iter().map(|c| (c.id, c)).collect();
                                let dirty_start = (origin + splice_in_sample as i64).max(0) as usize;
                                let dirty_end = splice_out_end_sample
                                    .map_or(expected_end, |s| origin + s as i64)
                                    .max(dirty_start as i64) as usize;
                                let range = dirty_start..dirty_end;
                                self.pending.insert(reference, range.clone());
                                if !self.mixer.invalidate_window(
                                    track_id,
                                    origin + splice_in_sample as i64,
                                    splice_out_end_sample.map(|s| origin + s as i64),
                                    Some(range),
                                ) {
                                    self.mixer.invalidate_track(
                                        track_id,
                                        Some(origin.max(0) as usize..expected_end.max(0) as usize),
                                    );
                                }
                            }
                        }
                        Ok(Update::Unchanged { controls, snapshot }) => {
                            if let Some(job) = self.jobs.get_mut(&reference) {
                                job.awaiting_prepare = false;
                            }
                            if let Some(output) = self.outputs.get_mut(&reference) {
                                output.controls = controls.into_iter().map(|c| (c.id, c)).collect();
                            }
                            self.record_previous(reference, snapshot);
                            self.remember(reference, false);
                            self.pending.remove(&reference);
                            self.errors.remove(&reference);
                            self.jobs.remove(&reference);
                        }
                        Ok(Update::Pitch { member, at, values }) => {
                            if let Some(output) = self.outputs.get_mut(&reference) {
                                if output.member_pitch.len() <= member {
                                    let frames = output.source.control_frames;
                                    output.member_pitch.resize_with(member + 1, || vec![f32::NAN; frames]);
                                }
                                if let Some(dest) = output.member_pitch.get_mut(member)
                                    && let Some(slot) = dest.get_mut(at..at + values.len())
                                {
                                    slot.copy_from_slice(&values);
                                }
                                if member == 0
                                    && let Some(slot) = output.pitch.get_mut(at..at + values.len())
                                {
                                    for (target, &midi) in slot.iter_mut().zip(&values) {
                                        *target = super::pitch::hz(midi);
                                    }
                                }
                            }
                        }
                        Ok(Update::Source(at,audio)) => {
                            if let Some(output)=self.outputs.get_mut(&reference)
                                && let Err(error)=output.source.append(at,audio) {
                                    self.errors.insert(reference,error);
                                    self.outputs.remove(&reference);
                                    self.pending.remove(&reference);
                                    self.jobs.remove(&reference);
                                    self.sync_needed = true;
                                }
                        }
                        Ok(Update::Yield(request)) => {self.requests.insert(reference,request);self.jobs.remove(&reference);}
                        Ok(Update::Complete { persist, snapshot }) => {
                            if let Some(output)=self.outputs.get_mut(&reference){output.source.complete=true;}
                            self.record_previous(reference, snapshot);
                            self.remember(reference, persist);
                            self.pending.remove(&reference);self.errors.remove(&reference);self.jobs.remove(&reference);
                        }
                        Err(e) => {
                            self.sync_needed = true;
                            self.errors.insert(reference, e);
                            self.outputs.remove(&reference);
                            self.previous.remove(&reference);
                            self.pending.remove(&reference);
                            self.jobs.remove(&reference);
                        }
                    }
                } else {self.jobs.remove(&reference);}
                changed = true;
            }
        }
        let need_preempt = !self.requests.is_empty();
        for job in self.jobs.values() {
            job.yield_now.store(need_preempt, Ordering::Relaxed);
        }
        // Several groups render at once: each render leaves cores idle in its sequential
        // stretches, and results do not depend on what else is running.
        while self.jobs.len() < super::render_workers::count()
            && let Some(reference) = self.requests.iter()
                .filter(|(id, _)| !self.jobs.contains_key(id))
                .filter(|(_, r)| {
                    self.jobs.is_empty()
                    || self.jobs.values().map(|j| j.weight).sum::<usize>() + r.weight <= WEIGHT_BUDGET
                })
                .min_by_key(|(id, request)| {
                    let frontier = request.offset + request.session.as_ref().map_or(0, |s| s.stream.ready() as i64);
                    let ended = self.pending.get(id).is_some_and(|range| range.end as i64 <= playhead);
                    let priority = if ended { 2 } else if frontier <= playhead { 0 } else { 1 };
                    (priority, frontier.abs_diff(playhead))
                }).map(|(id,_)|*id)
        {
            let request=self.requests.remove(&reference).unwrap();
            let job = self.spawn(request, ctx);
            self.jobs.insert(reference, job);
        }
        changed |= self.mixer.poll(&self.outputs, ctx);
        for (id,error) in self.mixer.errors() {self.errors.insert(id,error.clone());self.mix_errors.insert(id,error.clone());}
        changed
    }

    fn record_previous(&mut self, reference: u64, snapshot: Option<CompletedSnapshot>) {
        let Some(snapshot) = snapshot else { return };
        let Some(output) = self.outputs.get(&reference) else { return;
        };
        if !output.source.complete { return; }
        let old_prev = self.previous.get(&reference).cloned();
        let new_hashes = if snapshot.block_hashes.is_empty()
            && let Some(prep) = &snapshot.prepared
        {
            backend::block_hashes(&prep.members, &snapshot.tone, &snapshot.entry.identity, snapshot.ambient,
            )
        } else {
            snapshot.block_hashes
        };
        if let Some(old) = &old_prev
            && !old.block_hashes.is_empty()
            && old.block_hashes.len() == new_hashes.len()
        {
            cache_changed_blocks(
                &self.block_cache,
                &old.source,
                &old.pitch,
                &old.member_pitch,
                &old.block_hashes,
                &new_hashes,
                old.frames,
                old.waveform.as_deref(),
                old.trill_vibrato,
                old.local_performance,
                old.zero_gru_weights,
            );
            cache_changed_blocks(
                &self.block_cache,
                &output.source,
                &output.pitch,
                &output.member_pitch,
                &new_hashes,
                &old.block_hashes,
                snapshot.frames,
                snapshot.waveform.as_deref(),
                self.settings.trill_vibrato,
                self.settings.local_performance,
                self.zero_gru_weights,
            );
        }
        self.previous.insert(
            reference,
            Arc::new(PreviousGroup {
                selection: snapshot.entry.selection.clone(),
                identity: snapshot.entry.identity.clone(),
                entry: snapshot.entry,
                offset: snapshot.offset,
                ambient: snapshot.ambient,
                players: snapshot.players,
                frames: snapshot.frames,
                waveform: snapshot.waveform,
                zero_gru_weights: self.zero_gru_weights,
                trill_vibrato: self.settings.trill_vibrato,
                local_performance: self.settings.local_performance,
                raw_notes: snapshot.raw_notes,
                tone: snapshot.tone,
                prepared: snapshot.prepared,
                block_hashes: new_hashes,
                source: output.source.clone(),
                pitch: output.pitch.clone(),
                member_pitch: output.member_pitch.clone(),
            }),
        );
    }

    fn spawn(&self, mut request: Request, ctx: &eframe::egui::Context) -> Job {
        let settings = self.settings.clone();
        let zero = self.zero_gru_weights;
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let yield_now = Arc::new(AtomicBool::new(false));
        let yield_flag = Arc::clone(&yield_now);
        let wake = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let (hash, weight) = (request.hash, request.weight);
        let pitch_preview = request.pitch_preview;
        let (key, note_ids) = (request.key, request.note_ids.clone());
        let awaiting_prepare = request.previous.is_some();
        super::render_workers::spawn(move || {
            let result=crate::synthesis::execution::render_scope(
                crate::synthesis::execution::Cancellation::from_flag(stop.clone()),
                zero,
                || -> Result<Update,String> {
                if request.session.is_none()
                    && let Some(path) = request.cached.take()
                    && let Ok(hit) = super::render_cache::load(&path)
                    && let Some(controls) = hit.controls_for(&request.note_ids)
                {
                    let frames = hit.pitch.len();
                    let players = request.players;
                    if hit.pitch_only {
                        tx.send(Ok(Update::CachedPitch {
                            frames,
                            players,
                            controls,
                            pitch: hit.pitch,
                            member_pitch: hit.member_pitch,
                        }))
                        .map_err(|_| "Instrument render cancelled")?;
                        wake.request_repaint();
                    } else {
                        let waveform_path = request.waveform.as_ref().ok().and_then(|w| w.as_ref().map(|s| s.path.clone()));
                        tx.send(Ok(Update::Prepared { frames, players, controls,
                            })).map_err(|_|"Instrument render cancelled")?;
                        for (member, values) in hit.member_pitch.into_iter().enumerate() {
                            if !values.is_empty() {
                                tx.send(Ok(Update::Pitch { member, at: 0, values,
                                    })).map_err(|_|"Instrument render cancelled")?;
                            }
                        }
                        let mut at = 0;
                        for chunk in hit.chunks {
                            let chunk_frames = chunk.len() / (8 * request.players.max(1));
                            tx.send(Ok(Update::Source(at, chunk))).map_err(|_|"Instrument render cancelled")?;
                            at += chunk_frames;
                        }
                        wake.request_repaint();
                        return Ok(Update::Complete {
                            persist: false,
                            snapshot: Some(CompletedSnapshot {
                                raw_notes: std::mem::take(&mut request.raw_notes),
                                tone: std::mem::take(&mut request.tone),
                                prepared: None,
                                block_hashes: Vec::new(),
                                entry: request.entry.clone(),
                                waveform: waveform_path,
                                ambient: request.ambient,
                                players: request.players,
                                offset: request.offset,
                                frames,
                            }),
                        });
                    }
                }
                if request.session.is_none() {
                    let waveform_file = request.waveform.as_ref().map_err(Clone::clone)?.as_ref();
                    let waveform_path = waveform_file.map(|source| source.path.as_path());
                    let prepared_group = Arc::new(backend::prepare_group(
                        &settings,
                        &request.entry,
                        std::mem::take(&mut request.notes),
                        request.ambient,
                        request.players,
                        stop.clone(),
                        waveform_path,
                    )?);
                    let frames = prepared_group.frames;
                    let players = prepared_group.players;
                    let controls = prepared_group.controls.clone();
                    if request.pitch_preview {
                        return Ok(Update::PitchPreview {
                            frames,
                            controls,
                            member_pitch: backend::preview_pitch(&prepared_group, stop.clone())?,
                        });
                    }
                    let new_hashes = backend::block_hashes(
                        &prepared_group.members,
                        &request.tone,
                        &request.entry.identity,
                        request.ambient,
                    );

                    let mut chosen_partial = None;
                    if let Some(prev) = request.previous.take() {
                        let prev_prepared = match &prev.prepared {
                            Some(p) => Some(Arc::clone(p)),
                            None => backend::prepare_group(
                                &settings,
                                &prev.entry,
                                prev.raw_notes.clone(),
                                prev.ambient,
                                prev.players,
                                stop.clone(),
                                prev.waveform.as_deref(),
                            )
                            .ok()
                            .map(Arc::new),
                        };
                        if let Some(prev_group) = prev_prepared {
                            match backend::partial_eval_window(
                                &prev_group.members,
                                &prepared_group.members,
                                &prev.tone,
                                &request.tone,
                            ) {
                                backend::PartialPlan::Unchanged => {
                                    let snapshot = CompletedSnapshot {
                                        raw_notes: std::mem::take(&mut request.raw_notes),
                                        tone: std::mem::take(&mut request.tone),
                                        prepared: Some(prepared_group),
                                        block_hashes: new_hashes,
                                        entry: request.entry.clone(),
                                        waveform: waveform_path.map(|p| p.to_path_buf()),
                                        ambient: request.ambient,
                                        players,
                                        offset: request.offset,
                                        frames,
                                    };
                                    wake.request_repaint();
                                    return Ok(Update::Unchanged {
                                        controls,
                                        snapshot: Some(snapshot),
                                    });
                                }
                                backend::PartialPlan::Window {
                                    eval_begin,
                                    eval_end,
                                    dirty_begin,
                                    dirty_end,
                                    reuse_suffix,
                                } => {
                                    if let Some(restored) = try_restore_from_blocks(
                                        &prev,
                                        &new_hashes,
                                        &request.block_cache,
                                        frames,
                                        players,
                                        waveform_path,
                                        settings.trill_vibrato,
                                        settings.local_performance,
                                        zero,
                                    ) {
                                        let width = 8 * players.max(1);
                                        let splice_in_sample = restored.start_frame * HOP_SAMPLES;
                                        let suffix_start_sample = restored.end_frame * HOP_SAMPLES;
                                        let splice_out_end_sample =
                                            (restored.end_frame < frames).then_some(suffix_start_sample);
                                        let prefix_chunks = if splice_in_sample > 0 {
                                            prev.source.chunks_in_range(0, splice_in_sample)
                                        } else {
                                            Vec::new()
                                        };
                                        let suffix_chunks = if restored.end_frame < frames {
                                            prev.source
                                                .chunks_in_range(suffix_start_sample, prev.frames * HOP_SAMPLES,
                                                )
                                        } else {
                                            Vec::new()
                                        };
                                        let prefix_pitch =
                                            prev.pitch[..restored.start_frame.min(prev.pitch.len())].to_vec();
                                        let prefix_member_pitch = prev
                                            .member_pitch
                                            .iter()
                                            .map(|mp| {
                                                    mp[..restored.start_frame.min(mp.len())].to_vec()
                                                })
                                            .collect();
                                        let (suffix_pitch, suffix_member_pitch) =
                                            if restored.end_frame < prev.pitch.len() {
                                                (
                                                    prev.pitch[restored.end_frame..].to_vec(),
                                                    prev.member_pitch
                                                        .iter()
                                                        .map(|mp| {
                                                            mp[restored.end_frame.min(mp.len())..].to_vec()
                                                        })
                                                        .collect(),
                                                )
                                            } else {
                                                (Vec::new(), Vec::new())
                                            };
                                        tx.send(Ok(Update::PreparedPartial {
                                            frames,
                                            players,
                                            controls,
                                            splice_in_sample,
                                            splice_out_end_sample,
                                            prefix_chunks,
                                            prefix_pitch,
                                            prefix_member_pitch,
                                            suffix_pitch_start: restored.end_frame,
                                            suffix_pitch,
                                            suffix_member_pitch,
                                        }))
                                        .map_err(|_| "Instrument render cancelled")?;
                                        let mut emit_at = splice_in_sample;
                                        let mut frame_at = restored.start_frame;
                                        for block in restored.blocks {
                                            for (member, values) in block.member_pitch.iter().enumerate() {
                                                if !values.is_empty() {
                                                    tx.send(Ok(Update::Pitch {
                                                        member,
                                                        at: frame_at,
                                                        values: values.clone(),
                                                    }))
                                                    .map_err(|_| "Instrument render cancelled",
                                                        )?;
                                                }
                                            }
                                            let samples = block.source.len() / width;
                                            tx.send(Ok(Update::Source(emit_at, block.source.clone(),
                                                )))
                                                .map_err(|_| "Instrument render cancelled")?;
                                            emit_at += samples;
                                            frame_at += block.frames;
                                        }
                                        for chunk in suffix_chunks {
                                            let samples = chunk.len() / width;
                                            tx.send(Ok(Update::Source(emit_at, chunk)))
                                                .map_err(|_| "Instrument render cancelled")?;
                                            emit_at += samples;
                                        }
                                        wake.request_repaint();
                                        return Ok(Update::Complete {
                                            persist: true,
                                            snapshot: Some(CompletedSnapshot {
                                                raw_notes: std::mem::take(&mut request.raw_notes,
                                                    ),
                                                tone: std::mem::take(&mut request.tone),
                                                prepared: Some(prepared_group),
                                                block_hashes: new_hashes,
                                                entry: request.entry.clone(),
                                                waveform: waveform_path.map(|p| p.to_path_buf()),
                                                ambient: request.ambient,
                                                players,
                                                offset: request.offset,
                                                frames,
                                            }),
                                        });
                                    }
                                    chosen_partial = Some((
                                        prev,
                                        eval_begin,
                                        eval_end,
                                        dirty_begin,
                                        dirty_end,
                                        reuse_suffix,
                                    ));
                                }
                                backend::PartialPlan::Full => {}
                            }
                        }
                    }

                    if let Some((prev, eval_begin, eval_end, _dirty_begin, _dirty_end, reuse_suffix,
                        )) = chosen_partial {
                        let width = 8 * players.max(1);
                        let eval_samples = (eval_end - eval_begin) * HOP_SAMPLES;
                        let fade_samples = super::stitch::FADE_CONTROL_FRAMES * HOP_SAMPLES;
                        let seam_samples = super::stitch::SEAM_WINDOW_FRAMES * HOP_SAMPLES;
                        let splice_in_frame = eval_begin;
                        let splice_in_sample = eval_begin * HOP_SAMPLES;
                        let left_len = if eval_begin > 0 {
                            seam_samples
                                .min(eval_samples / 2)
                                .min(prev.frames * HOP_SAMPLES - splice_in_sample)
                        } else {
                            0
                        };
                        let eval_end_sample = eval_end * HOP_SAMPLES;
                        let splice_out_frame = reuse_suffix.then_some(eval_end);
                        let splice_out_end_sample = reuse_suffix.then_some(eval_end_sample);
                        let right_len = if reuse_suffix {
                            seam_samples
                                .min(eval_samples.saturating_sub(left_len))
                                .min(eval_end_sample)
                        } else {
                            0
                        };
                        let right_start_sample = eval_end_sample.saturating_sub(right_len);
                        let prefix_chunks = if splice_in_sample > 0 {
                            prev.source.chunks_in_range(0, splice_in_sample)
                        } else {
                            Vec::new()
                        };
                        let prev_left = if left_len > 0 {
                            prev.source.slice_samples(splice_in_sample, left_len)
                        } else {
                            Vec::new()
                        };
                        let prev_right = if right_len > 0 {
                            prev.source.slice_samples(right_start_sample, right_len)
                        } else {
                            Vec::new()
                        };
                        let suffix_chunks = if reuse_suffix {
                            prev.source
                                .chunks_in_range(eval_end_sample, prev.frames * HOP_SAMPLES)
                        } else {
                            Vec::new()
                        };
                        let left_pitch_hz = prev
                            .pitch
                            .get(eval_begin + left_len / (2 * HOP_SAMPLES))
                            .copied();
                        let right_pitch_hz = prev
                            .pitch
                            .get(eval_end.saturating_sub(right_len / (2 * HOP_SAMPLES)))
                            .copied();
                        let suffix_pitch_start = splice_out_frame.unwrap_or(frames);
                        let prefix_pitch = prev.pitch[..splice_in_frame.min(prev.pitch.len())].to_vec();
                        let prefix_member_pitch: Vec<Vec<f32>> = prev
                            .member_pitch
                            .iter()
                            .map(|mp| mp[..splice_in_frame.min(mp.len())].to_vec())
                            .collect();
                        let (suffix_pitch, suffix_member_pitch) = if reuse_suffix && suffix_pitch_start < prev.pitch.len() {
                            (
                                prev.pitch[suffix_pitch_start..].to_vec(),
                                prev.member_pitch
                                    .iter()
                                    .map(|mp| mp[suffix_pitch_start.min(mp.len())..].to_vec())
                                    .collect(),
                            )
                        } else {
                            (Vec::new(), Vec::new())
                        };
                        let stream = backend::start_window(
                            prepared_group.main.clone(),
                            prepared_group.wave_archive.clone(),
                            &prepared_group.members,
                            &request.tone,
                            eval_begin..eval_end,
                            stop.clone(),
                        )?;
                        tx.send(Ok(Update::PreparedPartial {
                            frames,
                            players,
                            controls,
                            splice_in_sample,
                            splice_out_end_sample,
                            prefix_chunks,
                            prefix_pitch,
                            prefix_member_pitch,
                            suffix_pitch_start,
                            suffix_pitch,
                            suffix_member_pitch,
                        }))
                        .map_err(|_| "Instrument render cancelled")?;
                        wake.request_repaint();
                        request.session = Some(Box::new(WorkerSession {
                            stream,
                            prepared: prepared_group,
                            raw_notes: std::mem::take(&mut request.raw_notes),
                            tone: std::mem::take(&mut request.tone),
                            block_hashes: new_hashes,
                            splice: Some(SpliceState {
                                eval_begin_sample: splice_in_sample,
                                splice_in_frame,
                                splice_out_frame,
                                splice_out_end_sample,
                                left_len,
                                right_start_sample: if reuse_suffix { right_start_sample } else { usize::MAX },
                                right_len,
                                fade_samples,
                                width,
                                prev_left,
                                new_left: Vec::with_capacity(left_len * width),
                                left_done: left_len == 0,
                                prev_right,
                                new_right: Vec::with_capacity(right_len * width),
                                right_done: right_len == 0,
                                left_pitch_hz,
                                right_pitch_hz,
                                suffix_chunks,
                                emitted_global: splice_in_sample,
                            }),
                        }));
                    } else {
                        let stream = backend::start_window(
                            prepared_group.main.clone(),
                            prepared_group.wave_archive.clone(),
                            &prepared_group.members,
                            &request.tone,
                            0..frames,
                            stop.clone(),
                        )?;
                        tx.send(Ok(Update::Prepared {
                            frames,
                            players,
                            controls,
                        }))
                        .map_err(|_| "Instrument render cancelled")?;
                        wake.request_repaint();
                        request.session = Some(Box::new(WorkerSession {
                            stream,
                            prepared: prepared_group,
                            raw_notes: std::mem::take(&mut request.raw_notes),
                            tone: std::mem::take(&mut request.tone),
                            block_hashes: new_hashes,
                            splice: None,
                        }));
                    }
                }
                let entry_clone = request.entry.clone();
                let waveform_clone = request.waveform.as_ref().ok().and_then(|w| w.as_ref().map(|s| s.path.clone()));
                let (ambient, players, offset) = (request.ambient, request.players, request.offset);
                let session = request.session.as_mut().unwrap();
                loop {
                    let splice_bounds = session.splice.as_ref().map(|s| (s.splice_in_frame, s.splice_out_frame));
                    let eval_begin_sample = session.splice.as_ref().map_or(0, |s| s.eval_begin_sample);
                    let finished = session.stream.advance_with_pitch(
                        stop.clone(),
                        &mut |at, pcm: Vec<f32>| {
                            if let Some(splice) = &mut session.splice {
                                let parts = splice.push_chunk(eval_begin_sample + at, &pcm);
                                if !parts.is_empty() {
                                    for (emit_at, out_pcm) in parts {
                                        tx.send(Ok(Update::Source(emit_at, Arc::from(out_pcm),
                                            )))
                                            .map_err(|_| "Instrument render cancelled")?;
                                    }
                                    wake.request_repaint();
                                }
                            } else {
                                tx.send(Ok(Update::Source(at, Arc::from(pcm))))
                                    .map_err(|_| "Instrument render cancelled")?;
                                wake.request_repaint();
                            }
                            Ok(())
                        },
                        &mut |member, at, values| {
                            let (clip_lo, clip_hi) = splice_bounds.map_or((0, usize::MAX), |(lo, hi)| {
                                        (lo, hi.unwrap_or(usize::MAX))
                                    });
                            let start = at.max(clip_lo);
                            let end = (at + values.len()).min(clip_hi);
                            if end > start {
                                let lo_off = start - at;
                                let hi_off = end - at;
                                tx.send(Ok(Update::Pitch {
                                    member,
                                    at: start,
                                    values: values[lo_off..hi_off].to_vec(),
                                }))
                                .map_err(|_| "Instrument render cancelled")?;
                            }
                            Ok(())
                        },
                    )?;
                    if finished {
                        if let Some(mut splice) = session.splice.take() {
                            for (emit_at, out_pcm) in splice.finish_pending() {
                                tx.send(Ok(Update::Source(emit_at, Arc::from(out_pcm))))
                                    .map_err(|_| "Instrument render cancelled")?;
                            }
                            if splice.splice_out_end_sample.is_some() {
                                let mut emit_at = splice.emitted_global;
                                for chunk in splice.suffix_chunks {
                                    let frames = chunk.len() / splice.width;
                                    tx.send(Ok(Update::Source(emit_at, chunk)))
                                        .map_err(|_| "Instrument render cancelled")?;
                                    emit_at += frames;
                                }
                            }
                            wake.request_repaint();
                        }
                        let snapshot = CompletedSnapshot {
                            raw_notes: std::mem::take(&mut session.raw_notes),
                            tone: std::mem::take(&mut session.tone),
                            prepared: Some(Arc::clone(&session.prepared)),
                            block_hashes: std::mem::take(&mut session.block_hashes),
                            entry: entry_clone,
                            waveform: waveform_clone,
                            ambient,
                            players,
                            offset,
                            frames: session.stream.frames,
                        };
                        return Ok(Update::Complete {
                            persist: true,
                            snapshot: Some(snapshot),
                        });
                    }
                    if yield_flag.load(Ordering::Relaxed) {
                        return Ok(Update::Yield(request));
                    }
                }
            },
            );
            let _=tx.send(result);
            wake.request_repaint();
        });
        Job {
            hash,
            pitch_preview,
            weight,
            key,
            note_ids,
            cancel,
            yield_now,
            awaiting_prepare,
            preserve_pitch: false,
            rx,
        }
    }
    /// Keeps the finished render of `reference` for identical future requests.
    fn remember(&mut self, reference: u64, persist: bool) {
        let (Some(job), Some(output)) = (self.jobs.get(&reference), self.outputs.get(&reference)) else { return;
        };
        let Some(controls) = job.note_ids.iter().map(|id| output.controls.get(id).cloned()).collect() else {
            return;
        };
        let rendered = super::render_cache::Rendered {
            pitch: output.pitch.clone(),
            member_pitch: output.member_pitch.clone(),
            controls,
            frames: output.source.frames,
            chunks: output.source.chunks.clone(),
            pitch_only: false,
        };
        self.cache.put(job.key, rendered, persist);
    }
    pub fn sync(
        &mut self,
        project: &Project,
        settings: InstrumentSettings,
        zero_gru_weights: bool,
        pitch_preview: bool,
        ctx: &eframe::egui::Context,
    ) {
        self.configure(settings, ctx);
        if self.zero_gru_weights != zero_gru_weights {
            self.zero_gru_weights = zero_gru_weights;
            self.reset();
        }
        for (id,error) in std::mem::take(&mut self.mix_errors) {
            if self.errors.get(&id)==Some(&error){self.errors.remove(&id);}
        }
        if project.tracks.iter().any(|t| t.is_instrument()) {
            self.ensure_scan(ctx);
        }
        let waveform = self.waveform_source();
        let mut retain = std::collections::BTreeSet::new();
        for track in &project.tracks {
            let Some(config) = &track.instrument else {
                continue;
            };
            let Some(entry) = self.for_track(track).cloned() else {
                let load_error = self.requested_selection(track).as_ref()
                    .and_then(|selection| self.load_error(selection));
                for reference in track.references() {
                    self.outputs.remove(&reference.id);
                    self.hashes.remove(&reference.id);
                    self.requests.remove(&reference.id);
                    self.jobs.remove(&reference.id);
                    if config.selection.is_none() && track.main_ref.database.get("name").is_none() {
                        continue;
                    }
                    if reference.mute
                        || !project
                            .group(&reference.group_id)
                            .is_some_and(|g| g.notes.iter().any(|n| !n.muted()))
                    {
                        continue;
                    }
                    retain.insert(reference.id);
                    if self.is_scanning() {
                        self.pending.insert(reference.id, 0..1);
                    } else {
                        self.pending.remove(&reference.id);
                        self.errors.insert(
                            reference.id,
                            load_error.clone()
                                .or_else(|| self.scan_error.clone()).unwrap_or_else(|| {
                                "Instrument is not installed or selected".into()
                            }),
                        );
                    }
                }
                continue;
            };
            let selected = &entry.selection;
            for reference in track.references() {
                let id = reference.id;
                if reference.mute {
                    continue;
                }
                let Some(group) = project.group(&reference.group_id) else {
                    continue;
                };
                let note_issues = crate::synthesis::plan::note_issues::timeline(
                    group.notes.iter().map(|note| {
                        (note.id, note.onset, note.duration, note.pitch, note.muted())
                    }), true);
                let (transpose,players)=match super::performance::transpose(reference).and_then(|t|super::players(reference).map(|n|(t,n))) {
                    Ok(value)=>value,
                    Err(error)=>{
                        retain.insert(id);self.outputs.remove(&id);self.pending.remove(&id);
                        self.hashes.remove(&id);self.requests.remove(&id);
                        self.jobs.remove(&id);
                        self.errors.insert(id,error);continue;
                    }
                };
                let playable = |note: &&crate::model::Note| {
                    !note.muted() && !note_issues.contains_key(&note.id)
                };
                let onsets:std::collections::BTreeSet<_>=group.notes.iter().filter(playable).map(|n|n.onset).collect();
                let ends:std::collections::BTreeSet<_>=group.notes.iter().filter(playable).map(|n|n.onset+n.duration).collect();
                let mut notes:Vec<_>=group.notes.iter().filter(playable).filter_map(|n|{
                    let onset=n.onset+reference.blick_offset;let end=onset+n.duration;
                    if end<=reference.blick_absolute_begin||onset>=reference.visible_end(){return None}
                    let start=(project.time.seconds_at(onset)*200.0).round() as i64;
                    let length=(project.time.seconds_at(end)*200.0).round() as i64-start;
                    let takes=n.extra.get("takes");let active=takes.and_then(|v|v.get("activeTakeId")).and_then(Value::as_u64).unwrap_or(0);
                    let take=takes.and_then(|v|v.get("takes")).and_then(Value::as_array).and_then(|a|a.iter().find(|t|t.get("id").and_then(Value::as_u64)==Some(active)));
                    Some(json!({
                        "id":n.id,"start":start,"length":length.max(1),
                        "score_start":project.time.seconds_at(onset),
                        "score_end":project.time.seconds_at(end),
                        "duration_ticks":n.duration,
                        "linked_before":ends.contains(&n.onset),
                        "linked_after":onsets.contains(&(n.onset+n.duration)),
                        "time_dispersion":n.attributes.get("cTimeDispersion").cloned().unwrap_or(json!(1.0)),
                        "pitch_dispersion":n.attributes.get("cPitchDispersion").cloned().unwrap_or(json!(0.0)),
                        "dynamic":n.attributes.get("dynamic").cloned().unwrap_or(json!(0.5)),
                        "automatic_dynamics":!n.attributes.get("dynamic").is_some_and(Value::is_number),
                        "automatic_articulations":n.attributes.get("articulationsFixed").and_then(Value::as_bool)==Some(false),
                        "direction":reference.extra.get("voice").and_then(|v|v.get("performanceDirection")).or_else(||track.main_ref.extra.get("voice").and_then(|v|v.get("performanceDirection")))
                            .cloned().unwrap_or(json!("")),
                        "articulations":n.attributes.get("articulations").cloned().unwrap_or(json!([])),
                        "vibrato_depth":n.attributes.get("dF0VbrMod").cloned().unwrap_or(json!(1.0)),
                        "vibrato_frequency":n.attributes.get("fF0VbrMod").cloned().unwrap_or(json!(0.0)),
                        "vibrato_hz":n.attributes.get("fF0Vbr").cloned(),
                        "vibrato_phase":n.attributes.get("pF0Vbr").cloned(),
                        "vibrato_envelope":super::vibrato::envelope(group.parameters.get("vibratoEnv"),n,length.max(1) as usize),
                        "dynamics_curve":super::note_dynamics::frames(n,length.max(1) as usize),
                        "pitch":(n.pitch+reference.pitch_offset) as f64+n.extra.get("detune").and_then(Value::as_f64).unwrap_or(0.0)/100.0+transpose,
                        "pitch_seed":take.and_then(|t|t.get("seedPitch")).and_then(Value::as_u64).unwrap_or(0),
                        "timbre_seed":take.and_then(|t|t.get("seedTimbre")).and_then(Value::as_u64).unwrap_or(0)
                    }))
                }).collect();
                notes.sort_by_key(|n| n["start"].as_i64().unwrap_or(0));
                if notes.is_empty() {
                    continue;
                }
                retain.insert(id);
                if !self.settings.can_render(&entry){
                    self.outputs.remove(&id);self.pending.remove(&id);self.requests.remove(&id);
                    let error = self.load_error(selected).unwrap_or_else(||
                        "Instrument auxiliary model is not installed in the selected version directory".into());
                    self.errors.insert(id, error);
                    continue;
                }
                let first = notes[0]["start"].as_i64().unwrap();
                let origin = (first - 100).div_euclid(8) * 8;
                let offset = origin * 240;
                for n in &mut notes {
                    n["start"] = json!(n["start"].as_i64().unwrap() - origin);
                }
                if let Err(error) = super::pitch_controls::apply(
                    group, &mut notes,
                ) {
                    self.outputs.remove(&id);
                    self.pending.remove(&id);
                    self.requests.remove(&id);
                    self.hashes.remove(&id);
                    self.jobs.remove(&id);
                    self.errors.insert(id, error);
                    continue;
                }
                let pitch_notes = match backend::display_notes(&notes, players) {
                    Ok(notes) => notes,
                    Err(error) => {
                        self.errors.insert(id, error);
                        self.requests.remove(&id);
                        self.jobs.remove(&id);
                        self.hashes.remove(&id);
                        self.outputs.remove(&id);
                        continue;
                    }
                };
                if let Some(output) = self.outputs.get_mut(&id) {
                    output.pitch_notes = pitch_notes.clone();
                }
                let frames = notes.iter().map(|note| {
                    note["start"].as_i64().unwrap() + note["length"].as_i64().unwrap() + 100
                }).max().unwrap_or(0).max(0) as usize;
                let tone = match super::performance::tone_shift(&project.time, group, reference, offset, frames,
                ) {
                    Ok(tone) => tone,
                    Err(error) => {
                        self.outputs.remove(&id);self.pending.remove(&id);self.requests.remove(&id);
                        self.hashes.remove(&id);self.jobs.remove(&id);
                        self.errors.insert(id, error);
                        continue;
                    }
                };
                let note_ids: Vec<u64> = notes.iter().map(|n| n["id"].as_u64().unwrap_or(0)).collect();
                let anonymous: Vec<Value> = notes.iter().cloned().map(|mut n| {
                    if let Some(note) = n.as_object_mut() { note.remove("id"); }
                    n
                }).collect();
                let encode = |notes: &Vec<Value>| {
                    serde_json::to_vec(&(
                    selected,
                    offset,
                    notes,
                    &tone,
                    config.ambient_seed,
                    players,
                    self.settings.key(selected),
                    &entry.identity,
                    &waveform,
                    zero_gru_weights,
                    self.settings.trill_vibrato,
                    self.settings.local_performance,
                    entry
                        .auxiliary
                        .as_ref()
                        ,
                    entry
                        .auxiliary
                        .as_ref()
                        .and_then(|p| std::fs::metadata(p).ok())
                        .map(|m| {
                            (
                                m.len(),
                                m.modified()
                                    .ok()
                                    .and_then(|d| d.duration_since(std::time::UNIX_EPOCH).ok())
                                    .map(|d| d.as_nanos()),
                            )
                        }),
                ))
                .unwrap()
                };
                let identity = encode(&notes);
                let hash = xxhash_rust::xxh3::xxh3_64(&identity);
                let key = xxhash_rust::xxh3::xxh3_64(&encode(&anonymous));
                if self.hashes.get(&id) == Some(&hash)
                    && (pitch_preview || !self.previewed.contains(&id))
                {
                    continue;
                }
                self.hashes.insert(id, hash);
                if pitch_preview {
                    self.previewed.insert(id);
                } else {
                    self.previewed.remove(&id);
                }
                self.errors.remove(&id);
                self.jobs.remove(&id);
                let raw_notes = notes.clone();
                let voice_rows: Vec<_> = notes.iter().map(|note| {
                    let start = note["start"].as_i64().unwrap();
                    super::VoiceNote {
                        start: note["score_start"].as_f64().unwrap_or(start as f64 / 200.0),
                        end: note["score_end"].as_f64().unwrap_or((start + note["length"].as_i64().unwrap()) as f64 / 200.0),
                        pitch: note["pitch"].as_f64().unwrap(),
                    }
                }).collect();
                let voice_count = super::polyphony::voices(&voice_rows).len();
                let weight = frames.min(STREAM_WORKING_FRAMES) * players.max(1) * voice_count;
                let end = (frames as i64 * 240 + offset).max(0) as usize;
                let wf_path = waveform.as_ref().ok().and_then(|w| w.as_ref().map(|s| s.path.clone()));
                if let Some(hit) = self.cache.get(key)
                    && let Some(controls) = hit.controls_for(&note_ids)
                {
                    self.pending.remove(&id);
                    self.previewed.remove(&id);
                    self.requests.remove(&id);
                    let source = hit.source(offset, end as i64, players);
                    let controls_map: BTreeMap<u64, super::EffectiveNote> = controls.into_iter().map(|c| (c.id, c)).collect();
                    self.previous.insert(
                        id,
                        Arc::new(PreviousGroup {
                            entry: entry.clone(),
                            selection: selected.clone(),
                            identity: entry.identity.clone(),
                            offset,
                            ambient: config.ambient_seed,
                            players,
                            frames,
                            waveform: wf_path,
                            zero_gru_weights,
                            trill_vibrato: self.settings.trill_vibrato,
                            local_performance: self.settings.local_performance,
                            raw_notes,
                            tone,
                            prepared: None,
                            block_hashes: Vec::new(),
                            source: source.clone(),
                            pitch: hit.pitch.clone(),
                            member_pitch: hit.member_pitch.clone(),
                        }),
                    );
                    self.outputs.insert(id, Output {
                        track: track.id,
                        origin: offset as f64 / 48000.,
                        pitch: hit.pitch.clone(),
                        member_pitch: hit.member_pitch.clone(),
                        pitch_notes: pitch_notes.clone(),
                        controls: controls_map,
                        source,
                    },
                    );
                    continue;
                }
                let prev = self
                    .previous
                    .get(&id)
                    .filter(|p| {
                        p.selection == *selected
                            && p.identity == entry.identity
                            && p.offset == offset
                            && p.ambient == config.ambient_seed
                            && p.players == players
                            && p.waveform == wf_path
                            && p.zero_gru_weights == zero_gru_weights
                            && p.trill_vibrato == self.settings.trill_vibrato
                            && p.local_performance == self.settings.local_performance
                            && self.outputs.contains_key(&id)
                    })
                    .cloned();
                if let Some(prev_ref) = &prev {
                    self.pending.insert(id, hint_dirty_range(prev_ref, &raw_notes, &tone, offset, end),
                    );
                } else {
                    self.outputs.remove(&id);
                    self.pending.insert(id, offset.max(0) as usize..end);
                    self.outputs.insert(
                        id,
                        Output {
                            track: track.id,
                            origin: offset as f64 / 48000.,
                            pitch: Vec::new(),
                            member_pitch: Vec::new(),
                            pitch_notes: pitch_notes.clone(),
                            controls: BTreeMap::new(),
                            source: super::mixing::Source {
                                origin: offset,
                                expected_end: end as i64,
                                players,
                                ..Default::default()
                            },
                        },
                    );
                }
                self.requests.insert(
                    id,
                    Request {
                        hash,
                        pitch_preview,
                        entry: entry.clone(),
                        notes,
                        raw_notes,
                        tone,
                        ambient: config.ambient_seed,
                        players,
                        offset,
                        session: None,
                        waveform: waveform.clone(),
                        key,
                        cached: super::render_cache::disk_path(key).filter(|path| path.is_file()),
                        previous: prev,
                        block_cache: Arc::clone(&self.block_cache),
                        weight,
                        note_ids,
                    },
                );
            }
        }
        self.pending.retain(|id, _| retain.contains(id));
        self.hashes.retain(|id, _| retain.contains(id));
        self.previewed.retain(|id| retain.contains(id));
        self.outputs.retain(|id, _| retain.contains(id));
        self.previous.retain(|id, _| retain.contains(id));
        self.errors.retain(|id, _| retain.contains(id));
        self.requests.retain(|id, _| retain.contains(id));
        self.jobs.retain(|id, _| retain.contains(id));
        let mut specifications=Vec::new();
        for track in &project.tracks {
            if track.instrument.is_none(){continue;}
            let Some(entry)=self.for_track(track).cloned() else {continue;
            };
            let references:Vec<_>=track.references().filter(|r| {
                    !r.mute && !self.errors.contains_key(&r.id) && self.outputs.contains_key(&r.id)
                }).map(|r|r.id).collect();
            if references.is_empty(){continue;}
            let effects=match track.mixer.get("fxParams") {
                Some(value)=>crate::synthesis::effects::Configuration::read(value),None=>Ok(Default::default()),
            };
            let effects=match effects {Ok(v)=>v,Err(e)=>{for id in references {self.errors.insert(id,e.clone());self.mix_errors.insert(id,e.clone());}continue;}};
            let performance:Result<Vec<_>,String>=references.iter().map(|id| {
                let reference=track.references().find(|r|r.id==*id).ok_or("Instrument group reference missing")?;
                let group=project.group(&reference.group_id).ok_or("Instrument group missing")?;
                super::performance::Performance::read(&project.time,group,reference,entry.gain_db,
                    )
            }).collect();
            let performance=match performance {Ok(v)=>v,Err(e)=>{for id in references {self.errors.insert(id,e.clone());self.mix_errors.insert(id,e.clone());}continue;}};
            let microphones=super::microphones::Configuration::read(track.mixer.get("micParams"),&entry.microphones,entry.room.as_deref(),
            );
            let microphones=match microphones {Ok(v)=>v,Err(e)=>{for id in references {self.errors.insert(id,e.clone());self.mix_errors.insert(id,e.clone());}continue;}};
            let room=microphones.room.name.clone();
            let mut mic_names = entry.microphones.clone();
            mic_names.sort();
            let mic_gains = microphones.stereo_gains(&mic_names);
            let room_pack=self.settings.room_pack();
            let room_identity=room_pack.as_ref().and_then(|p|std::fs::metadata(p).ok())
                .map(|m|(m.len(),m.modified().ok()));
            let inputs:Vec<_>=references.iter().map(|id|(id,self.hashes.get(id))).collect();
            let analysis_source_hash = xxhash_rust::xxh3::xxh3_64(
                &serde_json::to_vec(&(&inputs, &entry.identity, &mic_names, &room, &room_pack, &room_identity, &performance,
                )).unwrap(),
            );
            let mix_hash = xxhash_rust::xxh3::xxh3_64(
                &serde_json::to_vec(&(&references, &mic_names, &room, &room_pack, &room_identity, track.mixer.get("fxParams"), &performance,
                )).unwrap(),
            );
            let mut hash = xxhash_rust::xxh3::xxh3_64(&serde_json::to_vec(&(&inputs, mix_hash)).unwrap());
            let awaiting = references.iter().any(|id| {
                self.requests.get(id).is_some_and(|r| r.previous.is_some())
                    || self.jobs.get(id).is_some_and(|j| j.awaiting_prepare)
            });
            if awaiting
                && let Some(existing) = self.mixer.tracks.get(&track.id)
                && existing.spec_mix_hash() == mix_hash
            {
                hash = existing.spec_hash();
            }
            specifications.push(super::mixing::Specification {id:track.id,hash,mix_hash,analysis_source_hash,references,entry,mic_names,mic_gains,room,room_pack,effects,performance,
                accept_any_v4_signature: self.settings.accept_any_v4_signature,
            });
        }
        self.mixer.sync(specifications,&self.outputs);
        self.sync_needed = false;
    }

    pub fn needs_sync(&self) -> bool {
        self.sync_needed
    }
}

fn context_block_key(
    hashes: &[u64],
    block: usize,
    waveform: Option<&std::path::Path>,
    trill_vibrato: bool,
    local_performance: bool,
    zero_gru_weights: bool,
) -> u64 {
    let mut h = super::stitch::Fnv1a64::new();
    h.write_u64(block.checked_sub(1).and_then(|i| hashes.get(i)).copied().unwrap_or(0),
    );
    h.write_u64(hashes[block]);
    h.write_u64(hashes.get(block + 1).copied().unwrap_or(0));
    h.write(&[trill_vibrato as u8, local_performance as u8, zero_gru_weights as u8,
    ]);
    if let Some(p) = waveform {
        h.write_str(&p.to_string_lossy());
    }
    h.finish()
}

#[allow(clippy::too_many_arguments)]
fn cache_changed_blocks(
    cache: &std::sync::Mutex<super::stitch::BlockCache>,
    source: &super::mixing::Source,
    pitch: &[f32],
    member_pitch: &[Vec<f32>],
    hashes: &[u64],
    other_hashes: &[u64],
    frames: usize,
    waveform: Option<&std::path::Path>,
    trill_vibrato: bool,
    local_performance: bool,
    zero_gru_weights: bool,
) {
    let width = 8 * source.players.max(1);
    let Ok(mut guard) = cache.lock() else { return };
    for (b, &h) in hashes.iter().enumerate() {
        if other_hashes.get(b) == Some(&h) {
            continue;
        }
        let key = context_block_key(
            hashes,
            b,
            waveform,
            trill_vibrato,
            local_performance,
            zero_gru_weights,
        );
        if guard.get(key).is_some() {
            continue;
        }
        let b_start = b * super::stitch::BLOCK_CONTROL_FRAMES;
        let b_end = (b_start + super::stitch::BLOCK_CONTROL_FRAMES).min(frames);
        let sample_start = b_start * HOP_SAMPLES;
        let sample_len = (b_end - b_start) * HOP_SAMPLES;
        if sample_start + sample_len > source.frames {
            continue;
        }
        let block_pcm: Arc<[f32]> = Arc::from(source.slice_samples(sample_start, sample_len));
        if block_pcm.len() != sample_len * width {
            continue;
        }
        let block_pitch = if b_end <= pitch.len() {
            pitch[b_start..b_end].to_vec()
        } else {
            vec![0.0; b_end - b_start]
        };
        let block_member_pitch = member_pitch
            .iter()
            .map(|mp| {
                if b_end <= mp.len() {
                    mp[b_start..b_end].to_vec()
                } else {
                    vec![0.0; b_end - b_start]
                }
            })
            .collect();
        guard.put(
            key,
            Arc::new(super::stitch::CachedBlock {
                frames: b_end - b_start,
                source: block_pcm,
                pitch: block_pitch,
                member_pitch: block_member_pitch,
            }),
        );
    }
}

struct RestoredBlocks {
    start_frame: usize,
    end_frame: usize,
    blocks: Vec<Arc<super::stitch::CachedBlock>>,
}

#[allow(clippy::too_many_arguments)]
fn try_restore_from_blocks(
    prev: &PreviousGroup,
    new_hashes: &[u64],
    cache: &std::sync::Mutex<super::stitch::BlockCache>,
    frames: usize,
    players: usize,
    waveform: Option<&std::path::Path>,
    trill_vibrato: bool,
    local_performance: bool,
    zero_gru_weights: bool,
) -> Option<RestoredBlocks> {
    if prev.frames != frames
        || prev.players != players
        || new_hashes.is_empty()
        || prev.block_hashes.len() != new_hashes.len()
    {
        return None;
    }
    let first_diff = (0..new_hashes.len()).position(|b| prev.block_hashes[b] != new_hashes[b])?;
    let last_diff = (0..new_hashes.len()).rposition(|b| prev.block_hashes[b] != new_hashes[b])?;
    let guard = cache.lock().ok()?;
    let width = 8 * players.max(1);
    let mut blocks = Vec::with_capacity(last_diff - first_diff + 1);
    for b in first_diff..=last_diff {
        let b_start = b * super::stitch::BLOCK_CONTROL_FRAMES;
        let b_end = (b_start + super::stitch::BLOCK_CONTROL_FRAMES).min(frames);
        let expect_frames = b_end - b_start;
        let expect_len = expect_frames * HOP_SAMPLES * width;
        let hit = if prev.block_hashes[b] == new_hashes[b] {
            let sample_start = b_start * HOP_SAMPLES;
            let sample_len = expect_frames * HOP_SAMPLES;
            if sample_start + sample_len > prev.source.frames {
                return None;
            }
            Arc::new(super::stitch::CachedBlock {
                frames: expect_frames,
                source: Arc::from(prev.source.slice_samples(sample_start, sample_len)),
                pitch: prev.pitch.get(b_start..b_end)?.to_vec(),
                member_pitch: prev
                    .member_pitch
                    .iter()
                    .map(|mp| mp.get(b_start..b_end).unwrap_or(&[]).to_vec())
                    .collect(),
            })
        } else {
            let key = context_block_key(
                new_hashes,
                b,
                waveform,
                trill_vibrato,
                local_performance,
                zero_gru_weights,
            );
            guard.get(key)?
        };
        if hit.frames != expect_frames || hit.source.len() != expect_len {
            return None;
        }
        blocks.push(hit);
    }
    let start_frame = first_diff * super::stitch::BLOCK_CONTROL_FRAMES;
    let end_frame = ((last_diff + 1) * super::stitch::BLOCK_CONTROL_FRAMES).min(frames);
    Some(RestoredBlocks {
        start_frame,
        end_frame,
        blocks,
    })
}

impl SpliceState {
    fn push_chunk(&mut self, g_start: usize, raw_pcm: &[f32]) -> Vec<(usize, Vec<f32>)> {
        let width = self.width;
        if width == 0 || raw_pcm.is_empty() {
            return Vec::new();
        }
        let g_end = g_start + raw_pcm.len() / width;
        let left_end = self.eval_begin_sample + self.left_len;
        let right_start = self.right_start_sample;
        let mut out = Vec::new();

        if !self.left_done && self.left_len > 0 && g_start < left_end {
            let lo = g_start.max(self.eval_begin_sample);
            let hi = g_end.min(left_end);
            if hi > lo {
                self.new_left
                    .extend_from_slice(&raw_pcm[(lo - g_start) * width..(hi - g_start) * width]);
                if self.new_left.len() >= self.left_len * width {
                    let stitched = super::stitch::stitch_seam(
                        &self.prev_left,
                        &self.new_left[..self.left_len * width],
                        width,
                        self.fade_samples.min(self.left_len),
                        self.left_pitch_hz,
                    );
                    out.push((self.emitted_global, stitched));
                    self.emitted_global += self.left_len;
                    self.left_done = true;
                    self.prev_left.clear();
                    self.new_left.clear();
                }
            }
        }

        let mid_lo = g_start.max(left_end);
        let mid_hi = g_end.min(right_start);
        if mid_hi > mid_lo {
            let slice = raw_pcm[(mid_lo - g_start) * width..(mid_hi - g_start) * width].to_vec();
            out.push((self.emitted_global, slice));
            self.emitted_global += mid_hi - mid_lo;
        }

        if !self.right_done
            && self.right_len > 0
            && let Some(right_end) = self.splice_out_end_sample
            && g_end > right_start
        {
            let lo = g_start.max(right_start);
            let hi = g_end.min(right_end);
            if hi > lo {
                self.new_right
                    .extend_from_slice(&raw_pcm[(lo - g_start) * width..(hi - g_start) * width]);
                if self.new_right.len() >= self.right_len * width {
                    let stitched = super::stitch::stitch_seam(
                        &self.new_right[..self.right_len * width],
                        &self.prev_right,
                        width,
                        self.fade_samples.min(self.right_len),
                        self.right_pitch_hz,
                    );
                    out.push((self.emitted_global, stitched));
                    self.emitted_global += self.right_len;
                    self.right_done = true;
                    self.prev_right.clear();
                    self.new_right.clear();
                }
            }
        }
        out
    }

    fn finish_pending(&mut self) -> Vec<(usize, Vec<f32>)> {
        let mut out = Vec::new();
        if !self.left_done && !self.new_left.is_empty() {
            let n = self.new_left.len() / self.width;
            let stitched = super::stitch::stitch_seam(
                &self.prev_left[..(n * self.width).min(self.prev_left.len())],
                &self.new_left,
                self.width,
                self.fade_samples.min(n),
                self.left_pitch_hz,
            );
            self.emitted_global += stitched.len() / self.width;
            out.push((self.emitted_global - stitched.len() / self.width, stitched));
            self.left_done = true;
        }
        if !self.right_done && !self.new_right.is_empty() {
            let n = self.new_right.len() / self.width;
            let stitched = super::stitch::stitch_seam(
                &self.new_right,
                &self.prev_right[..(n * self.width).min(self.prev_right.len())],
                self.width,
                self.fade_samples.min(n),
                self.right_pitch_hz,
            );
            let at = self.emitted_global;
            self.emitted_global += stitched.len() / self.width;
            out.push((at, stitched));
            self.right_done = true;
        }
        out
    }
}

fn note_json_eq(a: &Value, b: &Value) -> bool {
    let (Some(oa), Some(ob)) = (a.as_object(), b.as_object()) else {
        return a == b;
    };
    oa.len() == ob.len()
        && oa
            .iter()
            .all(|(k, va)| k == "id" || ob.get(k).is_some_and(|vb| va == vb))
}

fn hint_dirty_range(
    prev: &PreviousGroup,
    new_notes: &[Value],
    new_tone: &[f32],
    offset: i64,
    end: usize,
) -> std::ops::Range<usize> {
    let min_n = prev.raw_notes.len().min(new_notes.len());
    let prefix = (0..min_n)
        .position(|i| !note_json_eq(&prev.raw_notes[i], &new_notes[i]))
        .unwrap_or(min_n);
    let mut dirty_begin = new_notes
        .get(prefix.saturating_sub(1))
        .and_then(|n| n["start"].as_i64())
        .map_or(prev.frames, |s| s.max(0) as usize);
    let mut dirty_end = new_notes
        .last()
        .map_or(0, |n| {
        (n["start"].as_i64().unwrap_or(0) + n["length"].as_i64().unwrap_or(0)).max(0) as usize
    });
    if prev.raw_notes.len() == new_notes.len() {
        let suffix = (0..min_n)
            .position(|k| {
                !note_json_eq(&prev.raw_notes[prev.raw_notes.len() - 1 - k], &new_notes[new_notes.len() - 1 - k],
                )
            })
            .unwrap_or(min_n);
        if let Some(last_dirty) = new_notes.get(new_notes.len().saturating_sub(suffix)) {
            dirty_end = (last_dirty["start"].as_i64().unwrap_or(0) + last_dirty["length"].as_i64().unwrap_or(0)).max(0) as usize;
        }
    }
    if prev.tone.len() == new_tone.len() {
        if let Some(t) = (0..new_tone.len()).position(|i| (prev.tone[i] - new_tone[i]).abs() > 1e-5) {
            dirty_begin = dirty_begin.min(t);
            let t_end = (0..new_tone.len()).rposition(|i| (prev.tone[i] - new_tone[i]).abs() > 1e-5).unwrap();
            dirty_end = dirty_end.max(t_end + 1);
        }
    } else {
        dirty_end = end.saturating_sub(offset.max(0) as usize) / HOP_SAMPLES;
    }
    let start_sample = (offset + (dirty_begin.saturating_sub(260) * HOP_SAMPLES) as i64).max(0) as usize;
    let end_sample = ((offset + ((dirty_end + 260) * HOP_SAMPLES) as i64).max(start_sample as i64) as usize).min(end);
    start_sample..end_sample.max(start_sample)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splice_chunk_crossfades_cleanly_at_boundaries() {
        let width = 8;
        let eval_begin_sample = 100;
        let left_len = 32;
        let right_len = 32;
        let right_start_sample = 168;
        let splice_out_end_sample = Some(200);
        let mut splice = SpliceState {
            eval_begin_sample,
            splice_in_frame: 0,
            splice_out_frame: None,
            splice_out_end_sample,
            left_len,
            right_start_sample,
            right_len,
            fade_samples: 8,
            width,
            prev_left: vec![1.0; left_len * width],
            new_left: Vec::new(),
            left_done: false,
            prev_right: vec![2.0; right_len * width],
            new_right: Vec::new(),
            right_done: false,
            left_pitch_hz: None,
            right_pitch_hz: None,
            suffix_chunks: Vec::new(),
            emitted_global: 100,
        };
        let raw_pcm = vec![10.0; 100 * width]; // g_start=100..200
        let mut parts = splice.push_chunk(100, &raw_pcm[..45 * width]);
        parts.extend(splice.push_chunk(145, &raw_pcm[45 * width..]));
        let flat: Vec<f32> = parts.into_iter().flat_map(|(_, v)| v).collect();
        assert_eq!(flat.len(), 100 * width);
        assert!((flat[0] - 1.0).abs() < 1e-6);
        assert!((flat[50 * width] - 10.0).abs() < 1e-6);
        assert!((flat[99 * width] - 2.0).abs() < 1e-6);
    }
}
