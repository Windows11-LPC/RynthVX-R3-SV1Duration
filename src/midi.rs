pub mod cleanup;
pub mod export;
pub mod recording;
mod instruments;
mod time;
mod track;

use crate::model::TimeAxis;
use midly::{Format, Timing};
use std::{fs::File, io::Read, path::Path};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TRACKS: usize = 256;
const MAX_ENTRIES: usize = 4096;
const MAX_EVENTS: usize = 2_000_000;
const MAX_NOTES: usize = 200_000;
const MAX_TEXT: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiTrackKind {
    Voice,
    Instrument,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlapHandling {
    Manual,
    Automatic,
    SplitVoices,
}

#[derive(Clone, Debug)]
pub struct MidiFile {
    pub tracks: Vec<MidiTrack>,
    pub time: TimeAxis,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MidiTrack {
    pub name: String,

    pub source_index: usize,

    pub channel: Option<u8>,
    pub instrument: String,
    pub notes: Vec<MidiNote>,
}

#[derive(Clone, Debug)]
pub struct MidiNote {
    pub onset: i64,
    pub duration: i64,
    pub pitch: i32,
    pub lyrics: Option<String>,
}

pub fn load(path: &Path) -> Result<MidiFile, String> {
    let file = File::open(path).map_err(|e| format!("Could not open MIDI file: {e}"))?;
    if file
        .metadata()
        .map_err(|e| format!("Could not read MIDI file: {e}"))?
        .len()
        > MAX_BYTES
    {
        return Err("MIDI files cannot exceed 64 MiB".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read MIDI file: {e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("MIDI files cannot exceed 64 MiB".into());
    }
    let (header, source_tracks) =
        midly::parse(&bytes).map_err(|e| format!("Invalid or incomplete MIDI file: {e}"))?;
    if header.format == Format::Sequential {
        return Err("Format 2 MIDI is unsupported; convert it to Format 0 or Format 1 first".into());
    }
    let ppqn = match header.timing {
        Timing::Metrical(ppqn) if ppqn.as_int() > 0 => ppqn.as_int(),
        Timing::Metrical(_) => return Err("MIDI ticks per quarter note cannot be zero".into()),
        Timing::Timecode(_, _) => return Err("SMPTE-timecode MIDI timing is unsupported".into()),
    };
    let declared_tracks = source_tracks.size_hint().0;
    if declared_tracks > MAX_TRACKS {
        return Err(format!("MIDI supports at most {MAX_TRACKS} source tracks"));
    }
    let mut budget = Budget::default();
    let mut time = time::TimeEvents::default();
    let mut warnings = Vec::new();
    let mut tracks = Vec::new();
    let mut count = 0;
    for (index, source) in source_tracks.enumerate() {
        count += 1;
        if count > MAX_TRACKS {
            return Err(format!("MIDI supports at most {MAX_TRACKS} source tracks"));
        }
        let events = source.map_err(|e| format!("Invalid MIDI track {}: {e}", index + 1))?;
        let parsed = track::parse(index, events, ppqn, &mut budget, &mut time, &mut warnings)?;
        if tracks.len() + parsed.len() > MAX_ENTRIES {
            return Err(format!(
                "Splitting MIDI channels exceeds {MAX_ENTRIES} tracks"
            ));
        }
        tracks.extend(parsed);
    }
    if count != declared_tracks
        || count == 0
        || (header.format == Format::SingleTrack && count != 1)
    {
        return Err("Actual MIDI track count does not match the header".into());
    }
    Ok(MidiFile {
        tracks,
        time: time.finish(ppqn, &mut warnings)?,
        warnings,
    })
}

#[derive(Default)]
struct Budget {
    events: usize,
    notes: usize,
}

impl Budget {
    fn event(&mut self) -> Result<(), String> {
        self.events += 1;
        if self.events > MAX_EVENTS {
            return Err(format!("MIDI exceeds {MAX_EVENTS} events and cannot be imported"));
        }
        Ok(())
    }

    fn note(&mut self) -> Result<(), String> {
        self.notes += 1;
        if self.notes > MAX_NOTES {
            return Err(format!("MIDI exceeds {MAX_NOTES} notes and cannot be imported"));
        }
        Ok(())
    }
}
