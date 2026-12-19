mod analysis;
mod block;
pub(crate) mod export;

use super::{Entry, native::room_stream::RoomStream};
use crate::synthesis::{audio::{ChannelLayout, OutputGains, RenderedAudio}, effects::{Configuration, Processor}};
use std::{collections::BTreeMap, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc}, thread};

#[derive(Clone, Default)]
pub struct Source {
    pub origin: i64,
    pub expected_end: i64,
    pub frames: usize,
    pub complete: bool,
    pub control_frames: usize,
    pub players: usize,
    pub chunks: Vec<Arc<[f32]>>,
}
impl Source {
    pub fn slice_samples(&self, start_frame: usize, frame_count: usize) -> Vec<f32> {
        let width = 8 * self.players.max(1);
        let mut out = Vec::with_capacity(frame_count * width);
        let end_frame = start_frame + frame_count;
        let mut pos = 0usize;
        for chunk in &self.chunks {
            let chunk_frames = chunk.len() / width;
            let chunk_end = pos + chunk_frames;
            if chunk_end > start_frame && pos < end_frame {
                let lo = start_frame.max(pos) - pos;
                let hi = end_frame.min(chunk_end) - pos;
                out.extend_from_slice(&chunk[lo * width..hi * width]);
            }
            pos = chunk_end;
            if pos >= end_frame {
                break;
            }
        }
        out
    }

    pub fn chunks_in_range(&self, start_frame: usize, end_frame: usize) -> Vec<Arc<[f32]>> {
        let width = 8 * self.players.max(1);
        let mut out = Vec::new();
        let mut pos = 0usize;
        for chunk in &self.chunks {
            let chunk_frames = chunk.len() / width;
            let chunk_end = pos + chunk_frames;
            if chunk_end > start_frame && pos < end_frame {
                let lo = start_frame.max(pos) - pos;
                let hi = end_frame.min(chunk_end) - pos;
                if lo == 0 && hi == chunk_frames {
                    out.push(Arc::clone(chunk));
                } else {
                    out.push(Arc::from(&chunk[lo * width..hi * width]));
                }
            }
            pos = chunk_end;
            if pos >= end_frame {
                break;
            }
        }
        out
    }

    pub fn append(&mut self, at: usize, samples: Arc<[f32]>) -> Result<(), String> {
        let width=8*self.players.max(1);
        if at != self.frames || !samples.len().is_multiple_of(width) {
            return Err("Discontinuous instrument source stream".into());
        }
        self.frames += samples.len()/width;
        self.chunks.push(samples);
        Ok(())
    }
    fn add(&self, origin: i64, output: &mut [[f32;4]], performance: &super::performance::Performance,member:Option<usize>) {
        let mut position = self.origin;
        let end = origin + output.len() as i64;
        let width=8*self.players.max(1);
        for chunk in &self.chunks {
            let chunk_end = position + (chunk.len()/width) as i64;
            let begin = origin.max(position);
            let stop = end.min(chunk_end);
            if stop > begin {
                let input = ((begin-position) as usize)*width;
                let destination = (begin-origin) as usize;
                let samples=&chunk[input..input+(stop-begin) as usize*width];
                let target=&mut output[destination..destination+(stop-begin) as usize];
                if let Some(member)=member {
                    performance.add_member(self.origin,self.control_frames,self.players.max(1),(begin-self.origin) as usize,samples,target,member);
                }else{performance.add(self.origin,self.control_frames,self.players.max(1),(begin-self.origin) as usize,samples,target);}
            }
            position = chunk_end;
            if position >= end { break; }
        }
    }
}

pub struct Specification {
    pub id: u64,
    pub hash: u64,
    pub mix_hash: u64,
    pub analysis_source_hash: u64,
    pub references: Vec<u64>,
    pub entry: Entry,
    pub accept_any_v4_signature: bool,
    pub mic_names: Vec<String>,
    pub mic_gains: BTreeMap<String, [f32; 2]>,
    pub room: String,
    pub room_pack: Option<std::path::PathBuf>,
    pub effects: Configuration,
    pub(crate) performance: Vec<super::performance::Performance>,
}

struct RetainedSuffix {
    start_sample: i64,
    stems: Vec<Vec<Arc<RenderedAudio>>>,
    pitch_signals: Vec<Vec<crate::synthesis::rendered::pitch_visibility::PitchSignal>>,
    waveforms: Vec<Arc<crate::synthesis::rendered::Waveform>>,
}

struct MixWindow {
    keep_prefix_end: i64,
    stop_at_sample: Option<i64>,
    suffix: Option<RetainedSuffix>,
}

pub struct Track {
    spec: Specification,
    state: Option<State>,
    window: Option<MixWindow>,
    pub mic_names: Vec<String>,
    pub(crate) mic_gains: Vec<Arc<OutputGains>>,
    pub stems: Vec<Vec<Arc<RenderedAudio>>>,
    pub waveforms: Vec<Arc<crate::synthesis::rendered::Waveform>>,
    pitch_signals: Vec<Vec<crate::synthesis::rendered::pitch_visibility::PitchSignal>>,
    pub pending: Option<std::ops::Range<usize>>,
    pub error: Option<String>,
    pub complete: bool,
    analysis: Vec<crate::synthesis::effects::analysis::Timeline>,
    effects_only: bool,
}
impl Track {
    pub fn spec_hash(&self) -> u64 {
        self.spec.hash
    }

    pub fn spec_mix_hash(&self) -> u64 {
        self.spec.mix_hash
    }

    pub(crate) fn effect_update(&self) -> bool {
        self.effects_only && !self.complete
    }

    fn from_spec(spec: Specification, pending: Option<std::ops::Range<usize>>) -> Self {
        let mic_names = spec.mic_names.clone();
        let mic_gains = mic_names
            .iter()
            .map(|name| Arc::new(OutputGains::new(spec.mic_gains.get(name).copied().unwrap_or([0.0; 2]))))
            .collect();
        let stems = vec![Vec::new(); mic_names.len()];
        let pitch_signals = (0..mic_names.len()).map(|_| Vec::new()).collect();
        let analysis = (0..mic_names.len()).map(|_| Default::default()).collect();
        Self {
            spec,
            state: None,
            window: None,
            mic_names,
            mic_gains,
            stems,
            waveforms: Vec::new(),
            pitch_signals,
            pending,
            error: None,
            complete: false,
            analysis,
            effects_only: false,
        }
    }

    pub fn update_mic_gains(&mut self, gains: &BTreeMap<String, [f32; 2]>) {
        for (name, atomic) in self.mic_names.iter().zip(&self.mic_gains) {
            atomic.set(gains.get(name).copied().unwrap_or([0.0; 2]));
        }
        self.spec.mic_gains = gains.clone();
    }

    pub fn mic_weight(&self, index: usize) -> f32 {
        let Some(gains) = self.mic_gains.get(index) else {
            return 0.0;
        };
        let g = gains.get();
        g[0].abs().max(g[1].abs())
    }

    pub fn pitch_visible(&self, seconds: f64) -> bool {
        let window = crate::synthesis::rendered::pitch_visibility::PITCH_WINDOW_SECONDS;
        self.pitch_signals.iter().enumerate().any(|(index, signals)| {
            let gain = self.mic_weight(index);
            if gain <= 0.0 { return false; }
            let first = signals.partition_point(|signal| signal.end_seconds() <= seconds - window);
            signals[first..].iter().take_while(|signal| signal.start_seconds() < seconds + window)
                .any(|signal| signal.visible(seconds, gain))
        })
    }
}
struct State {
    effects: Vec<Processor>,
    microphones: RoomStream,
    layout: Vec<Vec<(usize,usize)>>,
    origin: i64,
    cursor: i64,
}
struct Work {
    id: u64,
    hash: u64,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<(State, bool), String>>,
    pcm: mpsc::Receiver<Publication>,
}

enum Publication {
    Stems(Vec<PublishedStem>),
    Waveform(Arc<crate::synthesis::rendered::Waveform>),
    Analysis(i64, Vec<crate::synthesis::effects::analysis::Analysis>),
}

struct PublishedStem {
    audio: Arc<RenderedAudio>,
    pitch_signal: crate::synthesis::rendered::pitch_visibility::PitchSignal,
}
impl Drop for Work { fn drop(&mut self) { self.cancel.store(true, Ordering::Release); } }

#[derive(Default)]
pub struct Mixer { pub tracks: BTreeMap<u64, Track>, job: Option<Work> }
impl Mixer {
    pub fn busy(&self) -> bool { self.tracks.values().any(|t| !t.complete && t.error.is_none()) }
    pub fn reference_busy(&self, reference: u64) -> bool {
        self.tracks.values().any(|t|!t.complete && t.error.is_none() && t.spec.references.contains(&reference))
    }
    pub fn errors(&self) -> impl Iterator<Item=(u64, &String)> {
        self.tracks.values().filter_map(|t|t.error.as_ref().map(|e|(&t.spec.references,e)))
            .flat_map(|(ids,error)|ids.iter().map(move |id|(*id,error)))
    }
    pub fn clear(&mut self) { self.job=None;self.tracks.clear(); }

    pub fn invalidate_track(&mut self, track_id: u64, pending: Option<std::ops::Range<usize>>) {
        if self.job.as_ref().is_some_and(|j| j.id == track_id) {
            self.job = None;
        }
        if let Some(track) = self.tracks.get_mut(&track_id) {
            track.effects_only = false;
            track.state = None;
            track.window = None;
            track.complete = false;
            track.error = None;
            track.pending = pending;
            track.waveforms.clear();
            for timeline in &mut track.analysis { timeline.clear(); }
            for stem in &mut track.stems {
                stem.clear();
            }
            for sig in &mut track.pitch_signals {
                sig.clear();
            }
        }
    }

    pub fn invalidate_window(
        &mut self,
        track_id: u64,
        dirty_begin_sample: i64,
        dirty_end_sample: Option<i64>,
        new_pending: Option<std::ops::Range<usize>>,
    ) -> bool {
        let Some(track) = self.tracks.get_mut(&track_id) else {
            return false;
        };
        if track.error.is_some() || track.stems.is_empty() {
            return false;
        }
        let stem0 = &track.stems[0];
        let prefix_len = stem0.partition_point(|a| {
            (a.end_seconds() * 48000.0).round() as i64 <= dirty_begin_sample
        });
        let had_complete = track.complete;
        let existing_suffix = track.window.take().and_then(|w| w.suffix);
        if !had_complete && prefix_len == 0 && existing_suffix.is_none() {
            return false;
        }
        track.effects_only = false;
        if self.job.as_ref().is_some_and(|j| j.id == track_id) {
            self.job = None;
        }
        let stem0 = &track.stems[0];
        let keep_prefix_end = if prefix_len > 0 {
            (stem0[prefix_len - 1].end_seconds() * 48000.0).round() as i64
        } else {
            i64::MIN
        };
        let tail = if track.spec.effects.enabled() {
            (24000i64 + track.spec.effects.reverb.map_or(0, |p| (p.decay * 48000.) as i64)).min(960000)
        } else {
            0
        };
        let mut suffix = None;
        if let Some(dirty_end) = dirty_end_sample {
            let settled = dirty_end + 28_000 + tail;
            if had_complete {
                let s_idx = stem0.partition_point(|a| {
                    ((a.start_seconds() * 48000.0).round() as i64) < settled
                });
                if s_idx > prefix_len && s_idx < stem0.len() {
                    let start_sample = (stem0[s_idx].start_seconds() * 48000.0).round() as i64;
                    let suffix_stems = track.stems.iter_mut().map(|s| s.split_off(s_idx)).collect();
                    let suffix_signals = track
                        .pitch_signals
                        .iter_mut()
                        .map(|p| p.split_off(s_idx))
                        .collect();
                    let w_prefix = track.waveforms.partition_point(|w| {
                        (w.end_seconds() * 48000.0).round() as i64 <= keep_prefix_end
                    });
                    let w_suffix_idx = track.waveforms.partition_point(|w| {
                        ((w.start_seconds() * 48000.0).round() as i64) < start_sample
                    });
                    let suffix_waveforms = if w_suffix_idx <= track.waveforms.len() && w_suffix_idx >= w_prefix {
                        track.waveforms.split_off(w_suffix_idx)
                    } else {
                        Vec::new()
                    };
                    track.waveforms.truncate(w_prefix);
                    suffix = Some(RetainedSuffix {
                        start_sample,
                        stems: suffix_stems,
                        pitch_signals: suffix_signals,
                        waveforms: suffix_waveforms,
                    });
                }
            } else if let Some(mut old_suffix) = existing_suffix
                && let Some(old_stem0) = old_suffix.stems.first()
            {
                let trim_idx = old_stem0.partition_point(|a| {
                    ((a.start_seconds() * 48000.0).round() as i64) < settled
                });
                if trim_idx < old_stem0.len() {
                    let start_sample = (old_stem0[trim_idx].start_seconds() * 48000.0).round() as i64;
                    if trim_idx > 0 {
                        for s in &mut old_suffix.stems {
                            s.drain(..trim_idx);
                        }
                        for p in &mut old_suffix.pitch_signals {
                            p.drain(..trim_idx);
                        }
                        let w_trim = old_suffix.waveforms.partition_point(|w| {
                            ((w.start_seconds() * 48000.0).round() as i64) < start_sample
                        });
                        old_suffix.waveforms.drain(..w_trim);
                        old_suffix.start_sample = start_sample;
                    }
                    suffix = Some(old_suffix);
                }
            }
        }
        if suffix.is_none() || !had_complete {
            let w_prefix = track.waveforms.partition_point(|w| {
                (w.end_seconds() * 48000.0).round() as i64 <= keep_prefix_end
            });
            track.waveforms.truncate(w_prefix);
        }
        for s in &mut track.stems {
            s.truncate(prefix_len);
        }
        for p in &mut track.pitch_signals {
            p.truncate(prefix_len);
        }
        let stop_at_sample = suffix.as_ref().map(|s| s.start_sample);
        for timeline in &mut track.analysis {
            timeline.invalidate(keep_prefix_end, stop_at_sample.unwrap_or(i64::MAX));
        }
        track.state = None;
        track.complete = false;
        track.pending = new_pending;
        track.window = Some(MixWindow {
            keep_prefix_end,
            stop_at_sample,
            suffix,
        });
        true
    }

    pub fn sync(&mut self, specifications: Vec<Specification>, sources: &BTreeMap<u64, super::runtime::Output>) {
        let mut retained=std::collections::BTreeSet::new();
        for spec in specifications {
            retained.insert(spec.id);
            if let Some(track) = self.tracks.get_mut(&spec.id) {
                if track.spec.hash == spec.hash {
                    track.update_mic_gains(&spec.mic_gains);
                    continue;
                }
                if track.window.is_some() && track.spec.mix_hash == spec.mix_hash {
                    track.spec.hash = spec.hash;
                    track.spec.mic_gains = spec.mic_gains.clone();
                    track.update_mic_gains(&spec.mic_gains);
                    continue;
                }
            }
            if self.job.as_ref().is_some_and(|j| j.id == spec.id) { self.job = None; }
            let begin = spec.references.iter().filter_map(|r| sources.get(r)).map(|o| o.source.origin).min().unwrap_or(0).max(0) as usize;
            let end = spec.references.iter().filter_map(|r| sources.get(r)).map(|o| o.source.expected_end).max().unwrap_or(0).max(0) as usize;
            let analysis = self.tracks.get_mut(&spec.id)
                .filter(|track| track.spec.analysis_source_hash == spec.analysis_source_hash)
                .map(|track| std::mem::take(&mut track.analysis));
            let mut track = Track::from_spec(spec, Some(begin..end));
            if let Some(analysis) = analysis {
                track.analysis = analysis;
                track.effects_only = true;
            }
            self.tracks.insert(track.spec.id, track);
        }
        self.tracks.retain(|id,_|retained.contains(id));
        if self.job.as_ref().is_some_and(|j|!retained.contains(&j.id)) { self.job=None; }
    }
    pub fn poll(&mut self, sources: &BTreeMap<u64, super::runtime::Output>, ctx: &eframe::egui::Context) -> bool {
        let mut changed=false;
        if let Some(job)=&self.job {
            let track=self.tracks.get_mut(&job.id).unwrap();
            let publish = |track: &mut Track, publication: Publication| {
                let chunk = match publication {
                    Publication::Analysis(frame, values) => {
                        track.analysis.resize_with(values.len(), Default::default);
                        for (timeline, analysis) in track.analysis.iter_mut().zip(values) { timeline.insert(frame, analysis); }
                        return;
                    }
                    Publication::Waveform(waveform) => {
                        if track.stems.is_empty() {
                            advance_pending_end(&mut track.pending, waveform.end_seconds());
                        }
                        track.waveforms.push(waveform);
                        return;
                    }
                    Publication::Stems(chunk) => chunk,
                };
                if let Some(first) = chunk.first() {
                    advance_pending_end(&mut track.pending, first.audio.end_seconds());
                }
                for ((stem, signals), published) in track.stems.iter_mut().zip(&mut track.pitch_signals).zip(chunk) {
                    signals.push(published.pitch_signal);
                    stem.push(published.audio);
                }
            };
            while let Ok(chunk) = job.pcm.try_recv() {
                publish(track, chunk);
                changed = true;
            }
            let result=match job.rx.try_recv() {
                Ok(result)=>Some(result), Err(mpsc::TryRecvError::Disconnected)=>Some(Err("Instrument mixer stopped".into())),_=>None,
            };
            if let Some(result)=result {
                while let Ok(chunk) = job.pcm.try_recv() {
                    publish(track, chunk);
                }
                if track.spec.hash==job.hash {
                    match result {
                        Ok((state,done))=>{
                            track.state=Some(state);
                            track.complete=done;
                            if done {
                                if let Some(window) = track.window.take()
                                    && let Some(suffix) = window.suffix
                                {
                                    for (dst, src) in track.stems.iter_mut().zip(suffix.stems) {
                                        dst.extend(src);
                                    }
                                    for (dst, src) in track.pitch_signals.iter_mut().zip(suffix.pitch_signals) {
                                        dst.extend(src);
                                    }
                                    track.waveforms.extend(suffix.waveforms);
                                }
                                track.pending=None;
                            }
                        },
                        Err(error)=>{
                            track.error=Some(error);
                            track.window = None;
                            for stem in &mut track.stems { stem.clear(); }
                            track.waveforms.clear();
                            for timeline in &mut track.analysis { timeline.clear(); }
                            track.pending=None;
                        },
                    }
                }
                self.job=None;changed=true;
            }
        }
        if self.job.is_none() {
            let candidate=self.tracks.iter().filter(|(_,t)|!t.complete && t.error.is_none())
                .filter_map(|(&id,t)| {
                    let input:Option<Vec<_>>=t.spec.references.iter().map(|r|sources.get(r).map(|o|o.source.clone())).collect();
                    let input=input?;
                    let origin_min=input.iter().map(|s|s.origin).min()?;
                    let origin = if let Some(window) = &t.window
                        && window.keep_prefix_end > origin_min
                    {
                        (window.keep_prefix_end - 96_000).max(origin_min)
                    } else {
                        origin_min
                    };
                    let complete=input.iter().all(|s|s.complete);
                    let available=input.iter().filter(|s|!s.complete).map(|s|s.origin+s.frames as i64).min().unwrap_or(i64::MAX);
                    let source_end=input.iter().map(|s|s.origin+s.frames as i64).max()?;
                    let tail=if t.spec.effects.enabled() {
                        (24000i64 + t.spec.effects.reverb.map_or(0,|p|(p.decay*48000.) as i64)).min(960000)
                    } else {0};
                    let end = t.window.as_ref().and_then(|w| w.stop_at_sample).unwrap_or_else(|| {
                        source_end.saturating_add(if complete {tail} else {0})
                    });
                    let cursor=t.state.as_ref().map_or(origin,|s|s.cursor);
                    let has_full_window = available >= end && (t.window.as_ref().is_some_and(|w| w.stop_at_sample.is_some()) || complete);
                    let until=available.min(end).min(cursor+65536);
                    if until<=cursor && !(has_full_window && until==end) {return None;}
                    Some((id,origin,cursor,until,has_full_window && until==end,input))
                }).min_by_key(|c|c.2);
            if let Some((id,origin,_,until,done,input))=candidate {
                let track=self.tracks.get_mut(&id).unwrap();
                let mut state=track.state.take();
                let keep_prefix_end = track.window.as_ref().map_or(i64::MIN, |w| w.keep_prefix_end);
                let stop_at_sample = track.window.as_ref().and_then(|w| w.stop_at_sample);
                let main=track.spec.entry.main.clone();let mic_names=track.spec.mic_names.clone();let settings=track.spec.effects.clone();
                let room=track.spec.room.clone();let room_pack=track.spec.room_pack.clone();
                let performance=track.spec.performance.clone();
                let accept_any_v4_signature = track.spec.accept_any_v4_signature;
                let hash=track.spec.hash;let cancel=Arc::new(AtomicBool::new(false));let stop=cancel.clone();let wake=ctx.clone();
                let (tx,rx)=mpsc::channel();let (pcm_tx,pcm)=mpsc::channel();
                thread::spawn(move || {
                    let result=(|| -> Result<(State,bool),String> {
                        let groups:Vec<_>=input.iter().map(|s|s.players.max(1)).collect();
                        let mut state=match state.take() {Some(s)=>s,None=> {
                            let microphones=RoomStream::new(&main,&mic_names,&room,room_pack.as_deref(),accept_any_v4_signature,&groups)?;
                            let layout=microphones.layout();
                            let lanes=layout.len().max(1);
                            State{effects:(0..lanes).map(|_|Processor::new(&settings)).collect(),microphones,layout,origin,cursor:origin}
                        }};
                        let clip_min = keep_prefix_end.max(0);
                        let clip_max = stop_at_sample.unwrap_or(i64::MAX);
                        let mut emit = |at: usize, mut stems: Vec<Vec<f32>>| -> Result<(), String> {
                            let position = state.origin + at as i64;
                            if position < clip_min {
                                let skip = (clip_min - position) as usize;
                                for samples in &mut stems {
                                    let count = skip.min(samples.len());
                                    samples.drain(..count);
                                }
                            }
                            let emit_pos = position.max(clip_min);
                            if emit_pos >= clip_max {
                                return Ok(());
                            }
                            let max_len = (clip_max - emit_pos) as usize;
                            for samples in &mut stems {
                                if samples.len() > max_len {
                                    samples.truncate(max_len);
                                }
                            }
                            if stems.first().is_some_and(|s| !s.is_empty()) {
                                let mut rendered = Vec::with_capacity(stems.len());
                                for samples in stems {
                                    let audio = Arc::new(
                                        RenderedAudio::new(48000, emit_pos as f64 / 48000., ChannelLayout::Mono, samples)
                                            .map_err(|e| e.to_string())?,
                                    );
                                    let pitch_signal = crate::synthesis::rendered::pitch_visibility::PitchSignal::new(&audio);
                                    rendered.push(PublishedStem { audio, pitch_signal });
                                }
                                pcm_tx.send(Publication::Stems(rendered)).map_err(|_| "Instrument mix cancelled")?;
                                wake.request_repaint();
                            }
                            Ok(())
                        };
                        while state.cursor<until {
                            if stop.load(Ordering::Acquire) {return Err("Instrument mix cancelled".into());}
                            let count=(until-state.cursor).min(4096) as usize;
                            let mut block=block::mix(&input,&performance,&state.layout,state.microphones.spatial(),state.cursor,count);
                            let mut waveform = vec![0.0; count];
                            let mut analysis = Vec::new();
                            for (lane,frames) in block.iter_mut().enumerate() {
                                super::waveform::accumulate(frames, &mut waveform);
                                if settings.enabled() {
                                    analysis.push(state.effects[lane].process_monitored(frames));
                                } else {
                                    state.effects[lane].process(frames);
                                }
                            }
                            if !analysis.is_empty() && state.cursor >= clip_min && state.cursor < clip_max {
                                pcm_tx.send(Publication::Analysis(state.cursor, analysis)).map_err(|_| "Instrument mix cancelled")?;
                            }
                            let wf_start = state.cursor;
                            let wf_end = wf_start + count as i64;
                            if wf_end > clip_min && wf_start < clip_max {
                                let skip = (clip_min - wf_start).max(0) as usize;
                                let take = (wf_end.min(clip_max) - wf_start.max(clip_min)) as usize;
                                let trimmed: Vec<f32> = waveform.into_iter().skip(skip).take(take).collect();
                                if let Some(wf) = super::waveform::from_mixed(wf_start.max(clip_min), trimmed)? {
                                    pcm_tx.send(Publication::Waveform(wf)).map_err(|_| "Instrument mix cancelled")?;
                                }
                            }
                            state.microphones.feed(&block,count,false,&stop,&mut emit)?;
                            state.cursor+=count as i64;
                        }
                        if done {state.microphones.feed(&vec![Vec::new();state.effects.len()],0,true,&stop,&mut emit)?;}
                        Ok((state,done))
                    })();
                    let _=tx.send(result);wake.request_repaint();
                });
                self.job=Some(Work {id,hash,cancel,rx,pcm});
            }
        }
        changed
    }
}

fn advance_pending_end(pending: &mut Option<std::ops::Range<usize>>, end_seconds: f64) {
    if let Some(pending) = pending {
        let ready_end = (end_seconds * 48000.).round() as usize;
        pending.start = pending.start.max(ready_end);
        pending.end = pending.end.max(pending.start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_mic_gains_preserves_stems_and_state() {
        let make_spec = |decca: [f32; 2]| Specification {
            id: 1,
            hash: 42,
            mix_hash: 42,
            analysis_source_hash: 42,
            references: vec![1],
            entry: Entry {
                selection: crate::model::InstrumentSelection {
                    database_id: "id".into(),
                    revision: crate::synthesis::voice::VoiceRevision::release(100),
                },
                name: "Test".into(),
                vendor: String::new(),
                main: std::path::PathBuf::new(),
                auxiliary: None,
                pitch_range: None,
                gain_db: 0.0,
                microphones: vec!["Close-Spot".into(), "Decca-L".into()],
                close_microphones: BTreeMap::new(),
                identity: String::new(),
                room: None,
                artwork: None,
                explicit_vibrato: false,
                articulations: Default::default(),
            },
            accept_any_v4_signature: false,
            mic_names: vec!["Close-Spot".into(), "Decca-L".into()],
            mic_gains: BTreeMap::from([
                ("Close-Spot".into(), [1.0, 1.0]),
                ("Decca-L".into(), decca),
            ]),
            room: String::new(),
            room_pack: None,
            effects: Default::default(),
            performance: Vec::new(),
        };
        let mut mixer = Mixer::default();
        mixer.sync(vec![make_spec([0.0, 0.0])], &BTreeMap::new());
        let stem_audio = Arc::new(
            RenderedAudio::new(48_000, 0.0, ChannelLayout::Mono, vec![0.1; 100]).unwrap(),
        );
        mixer.tracks.get_mut(&1).unwrap().stems[0].push(stem_audio.clone());
        mixer.tracks.get_mut(&1).unwrap().complete = true;

        mixer.sync(vec![make_spec([0.75, 0.0])], &BTreeMap::new());

        let track = &mixer.tracks[&1];
        assert!(track.complete);
        assert_eq!(track.stems[0].len(), 1);
        assert!(Arc::ptr_eq(&track.stems[0][0], &stem_audio));
        assert!((track.mic_weight(1) - 0.75).abs() < 1e-6);
    }

    #[test]
    fn invalidate_window_preserves_prefix_and_suffix_stems() {
        let make_spec = |hash: u64| Specification {
            id: 1,
            hash,
            mix_hash: 7,
            analysis_source_hash: hash,
            references: vec![1],
            entry: Entry {
                selection: crate::model::InstrumentSelection {
                    database_id: "id".into(),
                    revision: crate::synthesis::voice::VoiceRevision::release(100),
                },
                name: "Test".into(),
                vendor: String::new(),
                main: std::path::PathBuf::new(),
                auxiliary: None,
                pitch_range: None,
                gain_db: 0.0,
                microphones: vec!["Close-Spot".into()],
                close_microphones: BTreeMap::new(),
                identity: String::new(),
                room: None,
                artwork: None,
                explicit_vibrato: false,
                articulations: Default::default(),
            },
            accept_any_v4_signature: false,
            mic_names: vec!["Close-Spot".into()],
            mic_gains: BTreeMap::from([("Close-Spot".into(), [1.0, 1.0])]),
            room: String::new(),
            room_pack: None,
            effects: Default::default(),
            performance: Vec::new(),
        };
        let mut mixer = Mixer::default();
        mixer.sync(vec![make_spec(10)], &BTreeMap::new());
        let track = mixer.tracks.get_mut(&1).unwrap();
        // Create 8 contiguous 1-second stem chunks (0s..8s)
        let mut prefix_keep = Vec::new();
        let mut suffix_keep = Vec::new();
        for s in 0..8 {
            let audio = Arc::new(
                RenderedAudio::new(48_000, s as f64, ChannelLayout::Mono, vec![0.1; 48_000]).unwrap(),
            );
            let sig = crate::synthesis::rendered::pitch_visibility::PitchSignal::new(&audio);
            if s < 2 {
                prefix_keep.push(audio.clone());
            }
            if s >= 4 {
                suffix_keep.push(audio.clone());
            }
            track.stems[0].push(audio);
            track.pitch_signals[0].push(sig);
        }
        track.complete = true;

        assert!(mixer.invalidate_window(1, 2 * 48_000, Some(3 * 48_000), Some(2 * 48_000..4 * 48_000)));
        mixer.sync(vec![make_spec(11)], &BTreeMap::new());
        let track = &mixer.tracks[&1];
        assert!(!track.complete);
        assert_eq!(track.stems[0].len(), 2);
        assert!(Arc::ptr_eq(&track.stems[0][0], &prefix_keep[0]));
        assert!(Arc::ptr_eq(&track.stems[0][1], &prefix_keep[1]));
        let window = track.window.as_ref().unwrap();
        assert_eq!(window.keep_prefix_end, 2 * 48_000);
        let suffix = window.suffix.as_ref().unwrap();
        assert_eq!(suffix.stems[0].len(), suffix_keep.len());
        assert!(Arc::ptr_eq(&suffix.stems[0][0], &suffix_keep[0]));

        // Editing again while incomplete preserves prefix and valid remaining suffix.
        assert!(mixer.invalidate_window(1, 48_000, Some(4 * 48_000), Some(48_000..5 * 48_000)));
        let track = &mixer.tracks[&1];
        assert!(!track.complete);
        assert_eq!(track.stems[0].len(), 1);
        assert!(Arc::ptr_eq(&track.stems[0][0], &prefix_keep[0]));
        let window2 = track.window.as_ref().unwrap();
        assert_eq!(window2.keep_prefix_end, 48_000);
        let suffix2 = window2.suffix.as_ref().unwrap();
        assert_eq!(suffix2.start_sample, 5 * 48_000);
        assert!(Arc::ptr_eq(&suffix2.stems[0][0], &suffix_keep[1]));
    }

    #[test]
    fn advance_pending_end_is_monotonic_and_clamps_end() {
        let mut pending = Some(48_000..96_000);
        advance_pending_end(&mut pending, 0.5);
        assert_eq!(pending, Some(48_000..96_000));

        advance_pending_end(&mut pending, 1.5);
        assert_eq!(pending, Some(72_000..96_000));

        advance_pending_end(&mut pending, 2.5);
        assert_eq!(pending, Some(120_000..120_000));
    }
}
