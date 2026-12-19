use super::VoiceNote;
use std::{collections::VecDeque, sync::Mutex};

struct Entry {
    notes: Vec<VoiceNote>,
    voices: Vec<Vec<usize>>,
}

static ENTRIES: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());
const MAX_NOTES: usize = 100_000;
const MAX_ENTRIES: usize = 16;

// Painting, pitch routing and synthesis share this deterministic partition.
// Compare the complete input so edits and tempo changes cannot reuse stale ids.
pub(super) fn get(notes: &[VoiceNote]) -> Option<Vec<Vec<usize>>> {
    let mut entries = ENTRIES.lock().expect("instrument voice cache");
    let index = entries.iter().position(|entry| entry.notes == notes)?;
    let entry = entries.remove(index).expect("cached voice partition");
    let voices = entry.voices.clone();
    entries.push_front(entry);
    Some(voices)
}

pub(super) fn insert(notes: &[VoiceNote], voices: &[Vec<usize>]) {
    if notes.len() > MAX_NOTES {
        return;
    }
    let mut entries = ENTRIES.lock().expect("instrument voice cache");
    if entries.iter().any(|entry| entry.notes == notes) {
        return;
    }
    while entries.len() >= MAX_ENTRIES
        || entries.iter().map(|entry| entry.notes.len()).sum::<usize>() + notes.len() > MAX_NOTES
    {
        entries.pop_back();
    }
    entries.push_front(Entry {
        notes: notes.to_vec(),
        voices: voices.to_vec(),
    });
}
