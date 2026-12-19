use crate::model::{Note, TimeAxis};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Instant};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quantization {
    #[default]
    Ask,
    None,
    Grid,
    Smart,
}

impl Quantization {
    pub const ALL: [Self; 4] = [Self::Ask, Self::None, Self::Grid, Self::Smart];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ask => "Ask me what to do",
            Self::None => "Do not quantize",
            Self::Grid => "Snap recorded notes to the grid",
            Self::Smart => "Run Smart Quantization on recorded notes",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Message {
    NoteOn { channel: u8, note: u8, velocity: u8 },
    NoteOff { channel: u8, note: u8 },
    Sustain { channel: u8, down: bool },
    AllNotesOff { channel: u8 },
}

impl Message {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let &[status, first, second, ..] = bytes else {
            return None;
        };
        if first > 127 || second > 127 {
            return None;
        }
        let channel = status & 15;
        match status & 0xf0 {
            0x90 if second > 0 => Some(Self::NoteOn {
                channel,
                note: first,
                velocity: second,
            }),
            0x80 | 0x90 => Some(Self::NoteOff {
                channel,
                note: first,
            }),
            0xb0 if first == 64 => Some(Self::Sustain {
                channel,
                down: second >= 64,
            }),
            0xb0 if first == 120 || first == 123 => Some(Self::AllNotesOff { channel }),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Event {
    pub at: Instant,
    pub seconds: Option<f64>,
    pub message: Message,
}

struct Held {
    onset: i64,
    velocity: u8,
    released: bool,
}

pub struct Capture {
    time: TimeAxis,
    started: Instant,
    clock_seconds: f64,
    clock_at: Instant,
    start: i64,
    position: i64,
    loop_range: Option<(i64, i64)>,
    held: BTreeMap<(u8, u8), Held>,
    sustain: [bool; 16],
    notes: Vec<Note>,
}

impl Capture {
    pub fn new(
        time: TimeAxis,
        start: i64,
        loop_range: Option<(i64, i64)>,
        started: Instant,
    ) -> Self {
        Self {
            clock_seconds: time.seconds_at(start),
            clock_at: started,
            time,
            started,
            start,
            position: start,
            loop_range,
            held: BTreeMap::new(),
            sustain: [false; 16],
            notes: Vec::new(),
        }
    }

    pub fn push(&mut self, event: Event) {
        // Ignore events that raced with arming or belong to the previous take.
        if event.at < self.started {
            return;
        }
        let seconds = event.seconds.unwrap_or_else(|| {
            self.clock_seconds
                + event
                    .at
                    .saturating_duration_since(self.clock_at)
                    .as_secs_f64()
        });
        self.advance_at(self.time.position_at(seconds).max(0), event.at);
        match event.message {
            Message::NoteOn {
                channel,
                note,
                velocity,
            } => {
                self.close((channel, note), self.position);
                self.held.insert(
                    (channel, note),
                    Held {
                        onset: self.position,
                        velocity,
                        released: false,
                    },
                );
            }
            Message::NoteOff { channel, note } => {
                if self.sustain[channel as usize] {
                    if let Some(held) = self.held.get_mut(&(channel, note)) {
                        held.released = true;
                    }
                } else {
                    self.close((channel, note), self.position);
                }
            }
            Message::Sustain { channel, down } => {
                self.sustain[channel as usize] = down;
                if !down {
                    let released: Vec<_> = self
                        .held
                        .iter()
                        .filter(|((c, _), held)| *c == channel && held.released)
                        .map(|(&key, _)| key)
                        .collect();
                    for key in released {
                        self.close(key, self.position);
                    }
                }
            }
            Message::AllNotesOff { channel } => {
                self.sustain[channel as usize] = false;
                let keys: Vec<_> = self
                    .held
                    .keys()
                    .filter(|(c, _)| *c == channel)
                    .copied()
                    .collect();
                for key in keys {
                    self.close(key, self.position);
                }
            }
        }
    }

    pub fn advance(&mut self, position: i64) {
        self.advance_at(position, Instant::now());
    }

    fn advance_at(&mut self, position: i64, at: Instant) {
        if position < self.position {
            if let Some((start, end)) = self.loop_range
                && self.position - position >= ((end - start) / 2).max(1)
            {
                let held = std::mem::take(&mut self.held);
                for (key, mut note) in held {
                    self.notes.push(recorded_note(key.1, &note, end));
                    note.onset = start;
                    self.held.insert(key, note);
                }
            } else {
                // A MIDI callback may sample the audio clock just after the UI frame did.
                // Keep that newer position until the next frame catches up.
                return;
            }
        }
        self.position = position;
        self.clock_seconds = self.time.seconds_at(position);
        self.clock_at = at;
    }

    fn close(&mut self, key: (u8, u8), end: i64) {
        if let Some(held) = self.held.remove(&key) {
            self.notes.push(recorded_note(key.1, &held, end));
        }
    }

    pub fn preview(&self) -> impl Iterator<Item = (i64, i64, i32)> + '_ {
        self.notes
            .iter()
            .map(|note| (note.onset, note.duration, note.pitch))
            .chain(self.held.iter().map(|((_, pitch), held)| {
                (
                    held.onset,
                    (self.position - held.onset).max(1),
                    i32::from(*pitch),
                )
            }))
    }

    pub fn finish(mut self) -> Vec<Note> {
        for ((_, pitch), held) in std::mem::take(&mut self.held) {
            self.notes.push(recorded_note(pitch, &held, self.position));
        }
        self.notes
            .retain(|note| note.onset >= self.start || self.loop_range.is_some());
        self.notes.sort_by_key(|note| note.onset);
        self.notes
    }
}

fn recorded_note(pitch: u8, held: &Held, end: i64) -> Note {
    let mut note = Note::new(
        held.onset,
        end.saturating_sub(held.onset).max(1),
        i32::from(pitch),
    );
    note.extra
        .insert("midiVelocity".into(), held.velocity.into());
    note
}
