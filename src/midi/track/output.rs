use super::{Channel, Track};
use crate::midi::{MidiNote, MidiTrack, instruments, time::scale_tick};
use std::collections::BTreeMap;

impl Track {
    pub(super) fn finish(
        mut self,
        index: usize,
        end: u64,
        ended: bool,
        ppqn: u16,
        warnings: &mut Vec<String>,
    ) -> Result<Vec<MidiTrack>, String> {

        for note in &mut self.notes {
            if note.end.is_none() {
                note.end = Some(end);
                self.diagnostics.dangling += 1;
            }
        }
        let mut onsets: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        for (index, note) in self.notes.iter().enumerate() {
            if note.end.is_some_and(|end| end > note.onset) {
                onsets.entry(note.onset).or_default().push(index);
            }
        }

        for (onset, lyrics) in std::mem::take(&mut self.lyrics) {
            let candidates = onsets.get(&onset).map(Vec::as_slice).unwrap_or_default();
            self.diagnostics.unmatched_lyrics += lyrics.len().saturating_sub(candidates.len());
            for (lyric, &note_index) in lyrics.into_iter().zip(candidates) {
                self.notes[note_index].lyrics = Some(lyric);
            }
        }
        let mut channels: BTreeMap<Channel, Vec<MidiNote>> = BTreeMap::new();
        for note in std::mem::take(&mut self.notes) {
            let onset = scale_tick(note.onset, ppqn)?;
            let end = scale_tick(note.end.expect("all notes closed above"), ppqn)?;
            if end <= onset {
                self.diagnostics.zero_duration += 1;
                continue;
            }
            channels.entry(note.channel).or_default().push(MidiNote {
                onset,
                duration: end - onset,
                pitch: i32::from(note.pitch),
                lyrics: note.lyrics,
            });
        }
        self.warn(index, ended, warnings);
        let name = if self.name.is_empty() {
            crate::lformat!("Track {}", index + 1)
        } else {
            self.name.clone()
        };
        if channels.is_empty() {
            return Ok(vec![MidiTrack {
                name,
                source_index: index,
                channel: None,
                instrument: self.instrument,
                notes: Vec::new(),
            }]);
        }
        let split = channels.len() > 1;
        let ports = channels.keys().any(|key| key.port != 0);
        Ok(channels
            .into_iter()
            .map(|(channel, mut notes)| {
                notes.sort_by_key(|note| (note.onset, note.pitch));
                let name = if split && ports {
                    crate::lformat!(
                        "{name} · Port {} / Channel {}",
                        channel.port + 1,
                        channel.number + 1
                    )
                } else if split {
                    crate::lformat!("{name} · Channel {}", channel.number + 1)
                } else {
                    name.clone()
                };
                let instrument = if !self.instrument.is_empty() {
                    self.instrument.clone()
                } else if channel.number == 9 {
                    "Drums".into()
                } else {
                    let programs = &self.used_programs[&channel];
                    let mut label = programs
                        .iter()
                        .take(3)
                        .map(|&program| instruments::name(program))
                        .collect::<Vec<_>>()
                        .join(" / ");
                    if programs.len() > 3 {
                        label.push_str(" / …");
                    }
                    label
                };
                MidiTrack {
                    name,
                    source_index: index,
                    channel: Some(channel.number),
                    instrument,
                    notes,
                }
            })
            .collect())
    }

    fn warn(&self, index: usize, ended: bool, warnings: &mut Vec<String>) {
        let diagnostics = &self.diagnostics;
        let mut details = Vec::new();
        if !ended {
            details.push("End marker missing; using the final event as the track endpoint".into());
        }
        if diagnostics.dangling > 0 {
            details.push(format!(
                "{} notes lack note-off events and were ended at the track endpoint",
                diagnostics.dangling
            ));
        }
        if diagnostics.unmatched_off > 0 {
            details.push(format!(
                "Ignored {} unmatched note-off events",
                diagnostics.unmatched_off
            ));
        }
        if diagnostics.zero_duration > 0 {
            details.push(format!(
                "Ignored {} notes without positive duration",
                diagnostics.zero_duration
            ));
        }
        if diagnostics.unmatched_lyrics > 0 {
            details.push(format!(
                "{} lyrics have no note starting at the same time and were not imported",
                diagnostics.unmatched_lyrics
            ));
        }
        if diagnostics.lossy_text > 0 {
            details.push("Contains non-UTF-8 text; unrecognized characters are shown as the replacement character".into());
        }
        if diagnostics.performance {
            details.push("Pedals, controllers, pitch bend, and aftertouch are not converted to voice parameters".into());
        }
        if diagnostics.smpte_offset {
            details.push("SMPTE playback start offset ignored; MIDI note relative timing retained".into());
        }
        if !details.is_empty() {
            warnings.push(format!("Track {}: {}", index + 1, details.join("；")));
        }
    }
}
