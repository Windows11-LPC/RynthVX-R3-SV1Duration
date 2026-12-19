//! Polyphonic instrument voice assignment.

mod cache;
mod search;
mod shortlist;

/// Preserve the unquantized score clock when assigning performance voices.
#[derive(Clone, Copy, PartialEq)]
pub struct VoiceNote {
    pub start: f64,
    pub end: f64,
    pub pitch: f64,
}

pub(crate) fn voices(notes: &[VoiceNote]) -> Vec<Vec<usize>> {
    if let Some(voices) = cache::get(notes) {
        return voices;
    }
    let assignments = search::assign(notes);
    let count = assignments.iter().max().map_or(0, |voice| voice + 1);
    let mut voices = vec![Vec::new(); count];
    for (index, voice) in assignments.into_iter().enumerate() {
        voices[voice].push(index);
    }
    for voice in &mut voices {
        voice.sort_by(|&left, &right| {
            notes[left]
                .start
                .total_cmp(&notes[right].start)
                .then_with(|| left.cmp(&right))
        });
    }
    cache::insert(notes, &voices);
    voices
}

/// Touching notes in the same performance voice can share a slur.
pub fn connected_pairs(notes: &[VoiceNote]) -> Vec<(usize, usize)> {
    voices(notes)
        .into_iter()
        .flat_map(|voice| {
            voice
                .windows(2)
                .filter_map(|pair| {
                    (notes[pair[0]].end == notes[pair[1]].start).then_some((pair[0], pair[1]))
                })
                .collect::<Vec<_>>()
        })
        .collect()
}
