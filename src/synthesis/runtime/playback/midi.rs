//! MIDI keyboard input: incoming notes play the piano audition voice.

use super::{Command, Snapshot};
use crate::midi::recording::{Event, Message};
use crate::synthesis::audio::PianoControl;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering},
        mpsc::Sender,
    },
    time::Instant,
};

const NO_NOTE: u8 = u8::MAX;

const CLIENT: &str = "RynthV";

/// Names of the MIDI input ports currently connected.
pub fn ports() -> Result<Vec<String>, String> {
    let input = midir::MidiInput::new(CLIENT).map_err(|error| error.to_string())?;
    Ok(input
        .ports()
        .iter()
        .filter_map(|port| input.port_name(port).ok())
        .collect())
}

pub(super) struct Connection {
    pub name: String,
    held: Arc<AtomicU8>,
    notes: Arc<[AtomicU64; 2]>,
    _connection: midir::MidiInputConnection<()>,
}

impl Connection {
    /// The key currently held on the MIDI keyboard.
    pub fn held_note(&self) -> Option<u8> {
        Some(self.held.load(Ordering::Acquire)).filter(|&note| note != NO_NOTE)
    }

    pub fn held_notes(&self) -> [u64; 2] {
        self.notes
            .each_ref()
            .map(|word| word.load(Ordering::Acquire))
    }
}

pub(super) fn connect(
    name: &str,
    piano: PianoControl,
    tx: Sender<Command>,
    state: Arc<Mutex<Snapshot>>,
    recording: Arc<Mutex<bool>>,
    events: Sender<Event>,
    repaint: eframe::egui::Context,
) -> Result<Connection, String> {
    let input = midir::MidiInput::new(CLIENT).map_err(|error| error.to_string())?;
    let port = input
        .ports()
        .into_iter()
        .find(|port| input.port_name(port).is_ok_and(|n| n == name))
        .ok_or_else(|| format!("MIDI input {name} is not connected"))?;
    // The latest key sounds; all held pitches remain visible in the piano roll.
    let held = Arc::new(AtomicU8::new(NO_NOTE));
    let shown = Arc::clone(&held);
    let notes = Arc::new([AtomicU64::new(0), AtomicU64::new(0)]);
    let shown_notes = Arc::clone(&notes);
    let mut channels = [0_u16; 128];
    let connection = input
        .connect(
            &port,
            "rynthv-input",
            move |_, message, _| {
                if let Ok(recording) = recording.lock()
                    && *recording
                    && let Some(message) = Message::parse(message)
                {
                    let at = Instant::now();
                    let seconds = state.lock().ok().and_then(|snapshot| {
                        snapshot
                            .control
                            .as_ref()
                            .filter(|control| snapshot.ready && control.is_playing())
                            .map(|control| control.position_seconds())
                    });
                    let _ = events.send(Event {
                        at,
                        seconds,
                        message,
                    });
                }
                let [status, note, velocity, ..] = *message else {
                    return;
                };
                let note = note & 0x7f;
                let channel = 1_u16 << (status & 0x0f);
                match status & 0xf0 {
                    0x90 if velocity > 0 => {
                        channels[usize::from(note)] |= channel;
                        notes[usize::from(note / 64)]
                            .fetch_or(1_u64 << (note % 64), Ordering::AcqRel);
                        held.store(note, Ordering::Release);
                        piano.set_note(Some(note));
                        let _ = tx.send(Command::Audition);
                        repaint.request_repaint();
                    }
                    0x80 | 0x90 => {
                        channels[usize::from(note)] &= !channel;
                        if channels[usize::from(note)] == 0 {
                            notes[usize::from(note / 64)]
                                .fetch_and(!(1_u64 << (note % 64)), Ordering::AcqRel);
                        }
                        if held.load(Ordering::Acquire) == note && channels[usize::from(note)] == 0
                        {
                            let next = channels
                                .iter()
                                .rposition(|&held| held != 0)
                                .map(|note| note as u8);
                            held.store(next.unwrap_or(NO_NOTE), Ordering::Release);
                            piano.set_note(next);
                        }
                        repaint.request_repaint();
                    }
                    0xb0 if matches!(note, 120 | 123) => {
                        for (pitch, held_channels) in channels.iter_mut().enumerate() {
                            *held_channels &= !channel;
                            if *held_channels == 0 {
                                notes[pitch / 64]
                                    .fetch_and(!(1_u64 << (pitch % 64)), Ordering::AcqRel);
                            }
                        }
                        let next = channels
                            .iter()
                            .rposition(|&held| held != 0)
                            .map(|note| note as u8);
                        held.store(next.unwrap_or(NO_NOTE), Ordering::Release);
                        piano.set_note(next);
                        repaint.request_repaint();
                    }
                    _ => {}
                }
            },
            (),
        )
        .map_err(|error| error.to_string())?;
    Ok(Connection {
        name: name.to_owned(),
        held: shown,
        notes: shown_notes,
        _connection: connection,
    })
}
