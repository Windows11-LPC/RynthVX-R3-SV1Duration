use crate::{
    midi::recording::{Event, Message},
    model::TimeAxis,
};
use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering},
    },
    time::Instant,
};

pub const VIRTUAL_MIDI_PORT: &str = "Plugin Virtual Device";
pub const MIDI_CHANNEL_COUNT: usize = 16;
pub const MIDI_CONTROLLERS_PER_CHANNEL: usize = 130;
pub const TOTAL_MIDI_PARAMS: usize = MIDI_CHANNEL_COUNT * MIDI_CONTROLLERS_PER_CHANNEL;
const NO_NOTE: u8 = u8::MAX;
const MAX_QUEUED_EVENTS: usize = 2048;

#[derive(Clone, Copy, Debug)]
pub struct VirtualMidiEvent {
    pub sample_offset: u32,
    pub status: u8,
    pub data1: u8,
    pub data2: u8,
    pub velocity: f32,
}

impl VirtualMidiEvent {
    pub fn note_on(sample_offset: u32, channel: u8, pitch: u8, velocity: f32) -> Self {
        let vel7 = ((velocity.clamp(0.0, 1.0)) * 127.0).round() as u8;
        Self {
            sample_offset,
            status: 0x90 | (channel & 0x0f),
            data1: pitch & 0x7f,
            data2: vel7.max(1),
            velocity: velocity.clamp(0.0, 1.0),
        }
    }

    pub fn note_off(sample_offset: u32, channel: u8, pitch: u8, velocity: f32) -> Self {
        let vel7 = ((velocity.clamp(0.0, 1.0)) * 127.0).round() as u8;
        Self {
            sample_offset,
            status: 0x80 | (channel & 0x0f),
            data1: pitch & 0x7f,
            data2: vel7,
            velocity: 0.0,
        }
    }

    pub fn cc(sample_offset: u32, channel: u8, controller: u8, value: u8) -> Self {
        Self {
            sample_offset,
            status: 0xb0 | (channel & 0x0f),
            data1: controller & 0x7f,
            data2: value & 0x7f,
            velocity: 0.0,
        }
    }

    pub fn to_bytes(self) -> [u8; 3] {
        [self.status, self.data1, self.data2]
    }
}

/// Lock-tolerant virtual MIDI & CC queue bridged between DAW `process()` and RynthV editor.
pub struct VirtualMidiQueue {
    editor_events: Mutex<VecDeque<(u32, [u8; 3])>>,
    audio_events: Mutex<VecDeque<VirtualMidiEvent>>,
    held_notes: [AtomicU64; 2],
    latest_note: AtomicU8,
    channel_masks: Mutex<[u16; 128]>,
    cc_values: Box<[AtomicU32]>,
}

impl Default for VirtualMidiQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl VirtualMidiQueue {
    pub fn new() -> Self {
        let cc_values = (0..TOTAL_MIDI_PARAMS)
            .map(|i| {
                let default_norm = if i % MIDI_CONTROLLERS_PER_CHANNEL == 129 {
                    0.5_f32
                } else {
                    0.0_f32
                };
                AtomicU32::new(default_norm.to_bits())
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            editor_events: Mutex::new(VecDeque::with_capacity(256)),
            audio_events: Mutex::new(VecDeque::with_capacity(256)),
            held_notes: [AtomicU64::new(0), AtomicU64::new(0)],
            latest_note: AtomicU8::new(NO_NOTE),
            channel_masks: Mutex::new([0; 128]),
            cc_values,
        }
    }

    /// Called on the realtime VST3 process thread (`try_lock` avoids priority inversion).
    pub fn push_rt_event(&self, event: VirtualMidiEvent) {
        self.update_held_bitmask(event.to_bytes());
        if let Ok(mut queue) = self.audio_events.try_lock() {
            if queue.len() >= MAX_QUEUED_EVENTS {
                queue.pop_front();
            }
            queue.push_back(event);
        }
        if let Ok(mut queue) = self.editor_events.try_lock() {
            if queue.len() >= MAX_QUEUED_EVENTS {
                queue.pop_front();
            }
            queue.push_back((event.sample_offset, event.to_bytes()));
        }
    }

    /// Maps VST3 `IMidiMapping` parameter `(0..2080)` changes on the realtime thread.
    pub fn push_cc_param(&self, param_id: u32, normalized: f64) {
        let idx = param_id as usize;
        if idx >= TOTAL_MIDI_PARAMS {
            return;
        }
        let clamped = (normalized as f32).clamp(0.0, 1.0);
        self.cc_values[idx].store(clamped.to_bits(), Ordering::Relaxed);
        let channel = (idx / MIDI_CONTROLLERS_PER_CHANNEL) as u8;
        let controller = idx % MIDI_CONTROLLERS_PER_CHANNEL;
        if controller < 128 {
            let value = (clamped * 127.0).round() as u8;
            if let Ok(mut queue) = self.editor_events.try_lock() {
                if queue.len() >= MAX_QUEUED_EVENTS {
                    queue.pop_front();
                }
                queue.push_back((0, [0xb0 | channel, controller as u8, value]));
            }
        }
    }

    pub fn cc_param_normalized(&self, param_id: u32) -> f64 {
        self.cc_values
            .get(param_id as usize)
            .map_or(0.0, |atom| f64::from(f32::from_bits(atom.load(Ordering::Relaxed))))
    }

    pub fn param_label(param_id: u32) -> String {
        let ch = (param_id as usize / MIDI_CONTROLLERS_PER_CHANNEL) + 1;
        let cc = param_id as usize % MIDI_CONTROLLERS_PER_CHANNEL;
        format!("MIDI CC {ch} {cc}")
    }

    pub fn drain_audio_events(&self, out: &mut Vec<VirtualMidiEvent>) {
        if let Ok(mut queue) = self.audio_events.try_lock() {
            out.extend(queue.drain(..));
        }
    }

    pub fn drain_for_recording(
        &self,
        sample_rate: f64,
        base_seconds: f64,
        playing: bool,
        time: &TimeAxis,
    ) -> Vec<Event> {
        let mut raw = Vec::new();
        if let Ok(mut queue) = self.editor_events.lock() {
            raw.extend(queue.drain(..));
        }
        let sr = if sample_rate.is_finite() && sample_rate > 0.0 {
            sample_rate
        } else {
            48_000.0
        };
        let _ = time;
        let now = Instant::now();
        raw.into_iter()
            .filter_map(|(offset, bytes)| {
                let message = Message::parse(&bytes)?;
                let seconds = playing.then_some(base_seconds + f64::from(offset) / sr);
                Some(Event {
                    at: now,
                    seconds,
                    message,
                })
            })
            .collect()
    }

    pub fn held_note(&self) -> Option<u8> {
        let note = self.latest_note.load(Ordering::Acquire);
        (note != NO_NOTE).then_some(note)
    }

    pub fn held_notes(&self) -> [u64; 2] {
        [
            self.held_notes[0].load(Ordering::Acquire),
            self.held_notes[1].load(Ordering::Acquire),
        ]
    }

    fn update_held_bitmask(&self, message: [u8; 3]) {
        let [status, data1, data2] = message;
        let pitch = data1 & 0x7f;
        let ch_mask = 1_u16 << (status & 0x0f);
        let Ok(mut channels) = self.channel_masks.try_lock() else {
            return;
        };
        match status & 0xf0 {
            0x90 if data2 > 0 => {
                channels[usize::from(pitch)] |= ch_mask;
                self.held_notes[usize::from(pitch / 64)]
                    .fetch_or(1_u64 << (pitch % 64), Ordering::AcqRel);
                self.latest_note.store(pitch, Ordering::Release);
            }
            0x80 | 0x90 => {
                channels[usize::from(pitch)] &= !ch_mask;
                if channels[usize::from(pitch)] == 0 {
                    self.held_notes[usize::from(pitch / 64)]
                        .fetch_and(!(1_u64 << (pitch % 64)), Ordering::AcqRel);
                }
                if self.latest_note.load(Ordering::Acquire) == pitch
                    && channels[usize::from(pitch)] == 0
                {
                    let next = channels.iter().rposition(|&m| m != 0).map(|n| n as u8);
                    self.latest_note.store(next.unwrap_or(NO_NOTE), Ordering::Release);
                }
            }
            0xb0 if matches!(pitch, 120 | 123) => {
                for (note_idx, mask) in channels.iter_mut().enumerate() {
                    *mask &= !ch_mask;
                    if *mask == 0 {
                        self.held_notes[note_idx / 64]
                            .fetch_and(!(1_u64 << (note_idx % 64)), Ordering::AcqRel);
                    }
                }
                let next = channels.iter().rposition(|&m| m != 0).map(|n| n as u8);
                self.latest_note.store(next.unwrap_or(NO_NOTE), Ordering::Release);
            }
            _ => {}
        }
    }
}
