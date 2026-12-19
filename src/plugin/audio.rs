use super::{
    MAX_PLUGIN_STEREO_BUSES, PluginChannelLayout, VirtualMidiEvent,
    midi::VirtualMidiQueue,
    transport::HostTransportSnapshot,
};
use crate::model::TimeAxis;
use crate::synthesis::{
    audio::{
        PlaybackSource, PluginMixer,
        live::LIVE_SAMPLE_RATE,
        piano::{preset::NotePreset, voice::Voice},
    },
    effects::floating_point,
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering},
    },
};

const MAX_MIDI_VOICES: usize = 16;
const NO_UI_NOTE: u8 = u8::MAX;

#[derive(Clone, Default)]
pub struct PluginMixSnapshot {
    pub source: Option<Arc<PlaybackSource>>,
    pub track_buses: HashMap<u64, usize>,
    pub master_gain: f32,
}

#[derive(Clone)]
struct SynthVoice {
    active: bool,
    releasing: bool,
    pitch: u8,
    channel: u8,
    velocity: f32,
    voice: Voice,
}

impl Default for SynthVoice {
    fn default() -> Self {
        Self {
            active: false,
            releasing: false,
            pitch: 0,
            channel: 0,
            velocity: 1.0,
            voice: Voice::default(),
        }
    }
}

struct RtRenderState {
    mixer: PluginMixer,
    bus_scratch: [[f32; 2]; MAX_PLUGIN_STEREO_BUSES],
    voices: [SynthVoice; MAX_MIDI_VOICES],
    ui_note: Option<u8>,
    midi_scratch: Vec<VirtualMidiEvent>,
    local_playing: bool,
    local_cursor_samples: f64,
    next_seed: u32,
}

impl Default for RtRenderState {
    fn default() -> Self {
        Self {
            mixer: PluginMixer::new(),
            bus_scratch: [[0.0; 2]; MAX_PLUGIN_STEREO_BUSES],
            voices: std::array::from_fn(|_| SynthVoice::default()),
            ui_note: None,
            midi_scratch: Vec::with_capacity(128),
            local_playing: false,
            local_cursor_samples: 0.0,
            next_seed: 1,
        }
    }
}

#[derive(Clone)]
pub struct AraRenderClip {
    pub start_playback_seconds: f64,
    pub duration_seconds: f64,
    pub start_source_seconds: f64,
    pub source_sample_rate: u32,
    pub channels: usize,
    pub samples: Arc<[f32]>,
    pub muted: bool,
}

pub struct PluginAudioEngine {
    snapshot_mailbox: Mutex<Option<Arc<PluginMixSnapshot>>>,
    active_snapshot: Mutex<Arc<PluginMixSnapshot>>,
    presets: Mutex<Arc<Vec<NotePreset>>>,
    rt: Mutex<RtRenderState>,
    sample_rate_bits: AtomicU64,
    layout: AtomicU8,
    master_gain_bits: AtomicU32,
    bypassed: AtomicBool,
    ui_audition_note: AtomicU8,
    local_playing: AtomicBool,
    local_seek_pending: AtomicBool,
    local_seek_seconds_bits: AtomicU64,
    local_position_seconds_bits: AtomicU64,
    time_axis: Mutex<TimeAxis>,
    ara_clips: Mutex<Arc<Vec<AraRenderClip>>>,
}

impl Default for PluginAudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginAudioEngine {
    pub fn new() -> Self {
        Self {
            snapshot_mailbox: Mutex::new(None),
            active_snapshot: Mutex::new(Arc::new(PluginMixSnapshot::default())),
            presets: Mutex::new(Arc::new(build_presets(f64::from(LIVE_SAMPLE_RATE)))),
            rt: Mutex::new(RtRenderState::default()),
            sample_rate_bits: AtomicU64::new(f64::from(LIVE_SAMPLE_RATE).to_bits()),
            layout: AtomicU8::new(PluginChannelLayout::MasterCombined.code() as u8),
            master_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
            bypassed: AtomicBool::new(false),
            ui_audition_note: AtomicU8::new(NO_UI_NOTE),
            local_playing: AtomicBool::new(false),
            local_seek_pending: AtomicBool::new(false),
            local_seek_seconds_bits: AtomicU64::new(0.0_f64.to_bits()),
            local_position_seconds_bits: AtomicU64::new(0.0_f64.to_bits()),
            time_axis: Mutex::new(TimeAxis::default()),
            ara_clips: Mutex::new(Arc::new(Vec::new())),
        }
    }

    /// Pre-computes piano presets at `sample_rate` off the audio callback.
    pub fn prepare(&self, sample_rate: f64, _max_block_size: usize) {
        let sr = if sample_rate.is_finite() && sample_rate >= 8_000.0 {
            sample_rate
        } else {
            f64::from(LIVE_SAMPLE_RATE)
        };
        let prev = f64::from_bits(self.sample_rate_bits.swap(sr.to_bits(), Ordering::AcqRel));
        if (prev - sr).abs() > 0.5 || self.presets.lock().is_ok_and(|p| p.is_empty()) {
            let built = Arc::new(build_presets(sr));
            if let Ok(mut presets) = self.presets.lock() {
                *presets = built;
            }
        }
        if let Ok(mut rt) = self.rt.lock() {
            rt.mixer.reset();
        }
    }

    pub fn set_channel_layout(&self, layout: PluginChannelLayout) {
        self.layout.store(layout.code() as u8, Ordering::Release);
    }

    pub fn channel_layout(&self) -> PluginChannelLayout {
        PluginChannelLayout::from_code(u32::from(self.layout.load(Ordering::Acquire)))
    }

    pub fn set_bypassed(&self, bypassed: bool) {
        self.bypassed.store(bypassed, Ordering::Release);
    }

    pub fn set_master_gain(&self, gain: f32) {
        self.master_gain_bits
            .store(gain.clamp(0.0, 4.0).to_bits(), Ordering::Release);
    }

    pub fn publish_snapshot(&self, snapshot: PluginMixSnapshot) {
        let arc = Arc::new(snapshot);
        if let Ok(mut slot) = self.snapshot_mailbox.lock() {
            *slot = Some(arc);
        }
    }

    pub fn clear_source(&self) {
        self.publish_snapshot(PluginMixSnapshot {
            source: None,
            track_buses: HashMap::new(),
            master_gain: f32::from_bits(self.master_gain_bits.load(Ordering::Relaxed)),
        });
    }

    pub fn set_ui_audition_note(&self, note: Option<u8>) {
        self.ui_audition_note
            .store(note.unwrap_or(NO_UI_NOTE), Ordering::Release);
    }

    pub fn set_local_transport(&self, playing: bool, seek_seconds: Option<f64>) {
        self.local_playing.store(playing, Ordering::Release);
        if let Some(secs) = seek_seconds {
            let clamped = secs.max(0.0);
            self.local_seek_seconds_bits
                .store(clamped.to_bits(), Ordering::Release);
            self.local_position_seconds_bits
                .store(clamped.to_bits(), Ordering::Release);
            self.local_seek_pending.store(true, Ordering::Release);
        }
    }

    pub fn is_local_playing(&self) -> bool {
        self.local_playing.load(Ordering::Acquire)
    }

    pub fn local_position_seconds(&self) -> f64 {
        f64::from_bits(self.local_position_seconds_bits.load(Ordering::Acquire))
    }

    pub fn set_time_axis(&self, time: &TimeAxis) {
        if let Ok(mut slot) = self.time_axis.lock()
            && *slot != *time
        {
            *slot = time.clone();
        }
    }

    pub fn effective_host_seconds(&self, transport: &HostTransportSnapshot) -> f64 {
        if let Ok(time) = self.time_axis.try_lock() {
            transport.effective_seconds(&time)
        } else {
            transport.project_time_seconds.max(0.0)
        }
    }

    pub fn publish_ara_clips(&self, clips: Vec<AraRenderClip>) {
        if let Ok(mut slot) = self.ara_clips.lock() {
            *slot = Arc::new(clips);
        }
    }

    pub fn drain_retired(&self) {
        if let Ok(rt) = self.rt.try_lock() {
            rt.mixer.drain_retired();
        }
    }

    /// Real-time VST3 `IAudioProcessor::process` audio synthesis & bus routing.
    /// Zero heap allocations in the steady state; non-blocking lock acquisition.
    pub fn render_block(
        &self,
        num_samples: usize,
        transport: &HostTransportSnapshot,
        midi: &VirtualMidiQueue,
        in_channels: &[&[f32]],
        out_channels: &mut [&mut [f32]],
    ) {
        for ch in out_channels.iter_mut() {
            let len = num_samples.min(ch.len());
            ch[..len].fill(0.0);
        }
        if num_samples == 0 || out_channels.is_empty() {
            return;
        }
        if self.bypassed.load(Ordering::Acquire) {
            pass_through(in_channels, out_channels, num_samples);
            return;
        }

        let _fp_guard = floating_point::Guard::enter();
        let host_sr = f64::from_bits(self.sample_rate_bits.load(Ordering::Acquire)).max(8_000.0);
        let layout = self.channel_layout();
        let isolate_asp = matches!(
            layout,
            PluginChannelLayout::MasterAspirationIsolated
                | PluginChannelLayout::TrackAspirationIsolated
        );
        let per_track = layout.per_track_routing();
        let gain_coeff = 1.0 - (-1.0 / (0.005 * host_sr as f32)).exp();
        let master_gain = f32::from_bits(self.master_gain_bits.load(Ordering::Acquire));

        let Ok(mut rt_guard) = self.rt.try_lock() else {
            return;
        };
        let rt = &mut *rt_guard;
        if let Ok(mut mailbox) = self.snapshot_mailbox.try_lock()
            && let Some(fresh) = mailbox.take()
            && let Ok(mut current) = self.active_snapshot.try_lock()
        {
            *current = fresh;
        }

        let snapshot = self
            .active_snapshot
            .try_lock()
            .map(|guard| Arc::clone(&guard))
            .ok();

        let presets = self
            .presets
            .try_lock()
            .map(|guard| Arc::clone(&guard))
            .ok();

        // Drain incoming DAW MIDI events + UI audition key into the voice bank.
        rt.midi_scratch.clear();
        let midi_scratch = &mut rt.midi_scratch;
        midi.drain_audio_events(midi_scratch);
        let events = std::mem::take(&mut rt.midi_scratch);
        let ui_note = match self.ui_audition_note.load(Ordering::Acquire) {
            NO_UI_NOTE => None,
            n => Some(n & 0x7f),
        };
        if ui_note != rt.ui_note {
            if let Some(prev) = rt.ui_note {
                release_midi_voice(&mut rt.voices, prev, 0xff);
            }
            if let (Some(note), Some(bank)) = (ui_note, presets.as_deref()) {
                trigger_midi_voice(&mut rt.voices, &mut rt.next_seed, bank, note, 0xff, 0.8);
            }
            rt.ui_note = ui_note;
        }

        let mut next_event_idx = 0usize;
        let step_48k = f64::from(LIVE_SAMPLE_RATE) / host_sr;
        let timeline_playing = if transport.playing {
            rt.local_playing = false;
            true
        } else {
            let local_play = self.local_playing.load(Ordering::Acquire);
            if self.local_seek_pending.swap(false, Ordering::AcqRel) {
                let secs = f64::from_bits(self.local_seek_seconds_bits.load(Ordering::Acquire));
                rt.local_cursor_samples = secs * host_sr;
            }
            rt.local_playing = local_play;
            local_play
        };

        let start_host_samples = if transport.playing {
            self.effective_host_seconds(transport) * host_sr
        } else {
            rt.local_cursor_samples
        };

        if timeline_playing {
            let start_48k = start_host_samples * step_48k;
            if let Some(ref snap) = snapshot
                && let Some(ref source) = snap.source
            {
                let session_ptr = Arc::as_ptr(source) as usize;
                let bus_scratch = &mut rt.bus_scratch;
                let track_buses = &snap.track_buses;
                rt.mixer.render_block(
                    source,
                    session_ptr,
                    start_48k,
                    step_48k,
                    gain_coeff,
                    num_samples,
                    isolate_asp,
                    per_track,
                    |track_id| track_buses.get(&track_id).copied().unwrap_or(0),
                    bus_scratch,
                    out_channels,
                );
            }

            // Mix any unmuted ARA region source audio fallback (in ARA2 FX plugin mode).
            if let Ok(clips) = self.ara_clips.try_lock()
                && !clips.is_empty()
            {
                mix_ara_clips(
                    &clips,
                    start_host_samples / host_sr,
                    host_sr,
                    num_samples,
                    out_channels,
                );
            }

            if !transport.playing {
                rt.local_cursor_samples += num_samples as f64;
                self.local_position_seconds_bits.store(
                    (rt.local_cursor_samples / host_sr).to_bits(),
                    Ordering::Release,
                );
            }
        } else if !in_channels.is_empty() {
            pass_through(in_channels, out_channels, num_samples);
        }

        // Render live VST3 MIDI + UI audition piano synthesizer into Bus 0.
        let attack_frames = (host_sr * 0.002).round().max(1.0) as u32;
        let minimum_frames = (host_sr * 0.032).round().max(1.0) as u32;
        let release_decay = 0.000_05_f32.powf(1.0 / (host_sr * 0.14).max(1.0) as f32);

        for sample_idx in 0..num_samples {
            while let Some(ev) = events.get(next_event_idx) {
                if (ev.sample_offset as usize) > sample_idx {
                    break;
                }
                let channel = ev.status & 0x0f;
                match ev.status & 0xf0 {
                    0x90 if ev.data2 > 0 => {
                        if let Some(bank) = presets.as_deref() {
                            trigger_midi_voice(
                                &mut rt.voices,
                                &mut rt.next_seed,
                                bank,
                                ev.data1 & 0x7f,
                                channel,
                                ev.velocity.max(0.05),
                            );
                        }
                    }
                    0x80 | 0x90 => {
                        release_midi_voice(&mut rt.voices, ev.data1 & 0x7f, channel);
                    }
                    0xb0 if matches!(ev.data1, 120 | 123) => {
                        for v in &mut rt.voices {
                            if v.channel == channel {
                                v.releasing = true;
                                v.voice.release();
                            }
                        }
                    }
                    _ => {}
                }
                next_event_idx += 1;
            }

            let mut synth_mix = 0.0_f32;
            for v in &mut rt.voices {
                if !v.active {
                    continue;
                }
                if !v.voice.active() {
                    v.active = false;
                    continue;
                }
                synth_mix += v.voice.sample(attack_frames, minimum_frames, release_decay) * v.velocity;
            }

            if synth_mix != 0.0 {
                if let Some(left) = out_channels.get_mut(0) {
                    left[sample_idx] += synth_mix;
                }
                if let Some(right) = out_channels.get_mut(1) {
                    right[sample_idx] += synth_mix;
                }
            }
        }
        rt.midi_scratch = events;
        rt.midi_scratch.clear();

        if (master_gain - 1.0).abs() > 1e-6 {
            for ch in out_channels.iter_mut() {
                let len = num_samples.min(ch.len());
                for s in ch[..len].iter_mut() {
                    *s *= master_gain;
                }
            }
        }
    }
}

fn build_presets(sample_rate: f64) -> Vec<NotePreset> {
    (0..=127_u8)
        .map(|note| NotePreset::new(note, sample_rate))
        .collect()
}

fn trigger_midi_voice(
    voices: &mut [SynthVoice; MAX_MIDI_VOICES],
    seed: &mut u32,
    presets: &[NotePreset],
    pitch: u8,
    channel: u8,
    velocity: f32,
) {
    let Some(preset) = presets.get(usize::from(pitch)) else {
        return;
    };
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    let slot = voices
        .iter()
        .position(|v| !v.active)
        .or_else(|| {
            voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.releasing)
                .max_by_key(|(_, v)| v.voice.age())
                .map(|(i, _)| i)
        })
        .unwrap_or_else(|| {
            voices
                .iter()
                .enumerate()
                .max_by_key(|(_, v)| v.voice.age())
                .map_or(0, |(i, _)| i)
        });
    voices[slot] = SynthVoice {
        active: true,
        releasing: false,
        pitch,
        channel,
        velocity,
        voice: Voice::strike(preset, *seed),
    };
}

fn release_midi_voice(voices: &mut [SynthVoice; MAX_MIDI_VOICES], pitch: u8, channel: u8) {
    for v in voices.iter_mut() {
        if v.active && v.pitch == pitch && v.channel == channel && !v.releasing {
            v.releasing = true;
            v.voice.release();
        }
    }
}

fn pass_through(in_channels: &[&[f32]], out_channels: &mut [&mut [f32]], num_samples: usize) {
    let pairs = in_channels.len().min(out_channels.len());
    for ch in 0..pairs {
        let len = num_samples.min(in_channels[ch].len()).min(out_channels[ch].len());
        out_channels[ch][..len].copy_from_slice(&in_channels[ch][..len]);
    }
}

fn mix_ara_clips(
    clips: &[AraRenderClip],
    start_seconds: f64,
    host_sr: f64,
    num_samples: usize,
    out_channels: &mut [&mut [f32]],
) {
    let block_end = start_seconds + num_samples as f64 / host_sr;
    for clip in clips {
        if clip.muted || clip.channels == 0 || clip.samples.is_empty() {
            continue;
        }
        let clip_end = clip.start_playback_seconds + clip.duration_seconds;
        if clip_end <= start_seconds || clip.start_playback_seconds >= block_end {
            continue;
        }
        let total_src_frames = clip.samples.len() / clip.channels;
        if total_src_frames == 0 {
            continue;
        }
        let src_sr = f64::from(clip.source_sample_rate.max(1));
        for idx in 0..num_samples {
            let t = start_seconds + idx as f64 / host_sr;
            if t < clip.start_playback_seconds || t >= clip_end {
                continue;
            }
            let src_t = (t - clip.start_playback_seconds) + clip.start_source_seconds;
            if src_t < 0.0 {
                continue;
            }
            let pos = src_t * src_sr;
            let frame_a = pos.floor() as usize;
            if frame_a >= total_src_frames {
                continue;
            }
            let frame_b = (frame_a + 1).min(total_src_frames - 1);
            let frac = pos.fract() as f32;
            for ch in 0..2 {
                if ch >= out_channels.len() || idx >= out_channels[ch].len() {
                    break;
                }
                let src_ch = ch.min(clip.channels - 1);
                let sa = clip.samples[frame_a * clip.channels + src_ch];
                let sb = clip.samples[frame_b * clip.channels + src_ch];
                out_channels[ch][idx] += sa + (sb - sa) * frac;
            }
        }
    }
}
