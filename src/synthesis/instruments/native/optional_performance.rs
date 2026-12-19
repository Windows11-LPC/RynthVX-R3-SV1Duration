use super::super::Entry;
use super::{
    Result,
    score::{Note, Record},
    tensor::Tensor,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::Hasher,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use xxhash_rust::xxh3::Xxh3;

const PHRASE_CACHE_CAPACITY: usize = 16_384;

#[derive(Serialize)]
struct ControllerNote<'a> {
    start: usize,
    length: usize,
    pitch: f64,
    direction: &'a str,
    articulation_seed: u32,
    dynamics_seed: u32,
    articulation_in: u32,
    articulation_out: u32,
    linked_after: bool,
    articulations: &'a [String],
    automatic_articulations: bool,
    dynamic: f32,
    automatic_dynamics: bool,
    vibrato_hz: Option<f32>,
    vibrato_phase: Option<f32>,
}

#[derive(Serialize)]
struct Request<'a> {
    version: u32,
    instrument: &'a str,
    vendor: &'a str,
    revision: String,
    notes: Vec<ControllerNote<'a>>,
    supported_articulations: &'a [String],
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Controls {
    dynamic: f32,
    drift: f32,
    articulations: Vec<String>,
    vibrato_hz: Option<f32>,
    vibrato_phase: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    version: u32,
    controls: Vec<Controls>,
}

#[derive(Default)]
struct PhraseCache {
    order: VecDeque<u128>,
    entries: HashMap<u128, Arc<Vec<Controls>>>,
}

impl PhraseCache {
    fn get(&self, key: u128) -> Option<Arc<Vec<Controls>>> {
        self.entries.get(&key).cloned()
    }

    fn insert(&mut self, key: u128, value: Arc<Vec<Controls>>) {
        if self.entries.contains_key(&key) {
            return;
        }
        if self.order.len() >= PHRASE_CACHE_CAPACITY
            && let Some(evicted) = self.order.pop_front()
        {
            self.entries.remove(&evicted);
        }
        self.order.push_back(key);
        self.entries.insert(key, value);
    }
}

fn phrase_cache() -> &'static Mutex<PhraseCache> {
    static CACHE: OnceLock<Mutex<PhraseCache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn controller_stamp() -> (u64, u128) {
    let Ok(path) = super::super::controller::path() else {
        return (0, 0);
    };
    let Ok(meta) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_nanos());
    (meta.len(), modified)
}

fn phrase_ranges(notes: &[Note]) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut first = 0;
    while first < notes.len() {
        let mut end = first + 1;
        while end < notes.len()
            && notes[end]
                .start
                .saturating_sub(notes[end - 1].start + notes[end - 1].length)
                < 200
        {
            end += 1;
        }
        ranges.push(first..end);
        first = end;
    }
    ranges
}

pub(super) fn prepare(
    entry: &Entry,
    notes: &mut [Note],
    records: &[Record],
    explicit_vibrato: bool,
    cancel: &Arc<AtomicBool>,
) -> Result<Tensor> {
    let mut supported_list = entry.articulations.supported();
    supported_list.sort();
    supported_list.dedup();
    let supported: HashSet<String> = supported_list.iter().cloned().collect();
    let ranges = phrase_ranges(notes);
    let stamp = controller_stamp();
    let revision = entry.selection.revision.to_string();

    let mut phrase_keys = Vec::with_capacity(ranges.len());
    let mut cached_phrases: Vec<Option<Arc<Vec<Controls>>>> = vec![None; ranges.len()];
    let mut missing: Vec<(u128, usize, Vec<u8>)> = Vec::new();
    let mut seen_missing = HashSet::new();

    for (idx, range) in ranges.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Instrument performance preparation cancelled".into());
        }
        let phrase = &notes[range.clone()];
        let origin = phrase[0]
            .performance_origin
            .unwrap_or_else(|| phrase[0].start.saturating_sub(100) / 8 * 8);
        let request = Request {
            version: 2,
            instrument: &entry.name,
            vendor: &entry.vendor,
            revision: revision.clone(),
            notes: phrase
                .iter()
                .map(|note| ControllerNote {
                    start: note.start - origin,
                    length: note.length,
                    pitch: note.pitch,
                    direction: &note.direction,
                    articulation_seed: note.articulation_seed,
                    dynamics_seed: note.dynamics_seed,
                    articulation_in: note.articulation_in,
                    articulation_out: note.articulation_out,
                    linked_after: note.linked_after,
                    articulations: &note.articulations,
                    automatic_articulations: note.automatic_articulations,
                    dynamic: note.dynamic,
                    automatic_dynamics: note.automatic_dynamics,
                    vibrato_hz: note.vibrato_hz,
                    vibrato_phase: note.vibrato_phase,
                })
                .collect(),
            supported_articulations: &supported_list,
        };
        let encoded = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
        let mut hasher = Xxh3::new();
        hasher.write_u64(stamp.0);
        hasher.write_u128(stamp.1);
        hasher.write(&encoded);
        let key = hasher.digest128();
        phrase_keys.push(key);

        if let Some(hit) = phrase_cache()
            .lock()
            .ok()
            .and_then(|guard| guard.get(key))
            .filter(|hit| hit.len() == phrase.len())
        {
            cached_phrases[idx] = Some(hit);
        } else if seen_missing.insert(key) {
            missing.push((key, phrase.len(), encoded));
        }
    }

    if !missing.is_empty() {
        let computed = super::compute::map(&missing, Arc::clone(cancel), |(key, expected_len, encoded)| {
            let output = super::super::controller::evaluate(encoded, cancel)?;
            let response: Response = serde_json::from_slice(&output)
                .map_err(|error| format!("Invalid instrument controller response: {error}"))?;
            if response.version != 2 || response.controls.len() != *expected_len {
                return Err(
                    "Instrument controller needs updating: performance protocol or note count mismatch"
                        .into(),
                );
            }
            Ok((*key, Arc::new(response.controls)))
        })?;
        let mut freshly_computed = HashMap::with_capacity(computed.len());
        if let Ok(mut guard) = phrase_cache().lock() {
            for (key, value) in &computed {
                guard.insert(*key, Arc::clone(value));
            }
        }
        for (key, value) in computed {
            freshly_computed.insert(key, value);
        }
        for (idx, slot) in cached_phrases.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = freshly_computed.get(&phrase_keys[idx]).cloned();
            }
        }
    }

    let mut controls = Vec::with_capacity(notes.len());
    for phrase in cached_phrases {
        let phrase = phrase.ok_or("Missing instrument performance controls")?;
        controls.extend(phrase.iter().cloned());
    }
    for (note, control) in notes.iter().zip(&controls) {
        if !control.dynamic.is_finite()
            || !(0.0..=1.0).contains(&control.dynamic)
            || !control.drift.is_finite()
            || !control.vibrato_phase.is_finite()
            || control
                .vibrato_hz
                .is_some_and(|hz| !hz.is_finite() || !(4.0..=8.0).contains(&hz))
            || control
                .articulations
                .iter()
                .any(|name| note.automatic_articulations && !supported.contains(name))
        {
            return Err("Instrument controller returned invalid performance controls".into());
        }
    }
    for (note, control) in notes.iter_mut().zip(&controls) {
        if note.automatic_articulations {
            note.articulations.clone_from(&control.articulations);
        }
    }
    let width = if explicit_vibrato { 5 } else { 2 };
    let mut data = vec![0.; records.len() * width];
    for (row, record) in records.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Instrument performance preparation cancelled".into());
        }
        let note = &notes[record.owner];
        let control = &controls[record.owner];
        let output = &mut data[row * width..(row + 1) * width];
        output[0] = if note.automatic_dynamics {
            control.dynamic
        } else {
            note.dynamic
        };
        output[1] = control.drift;
        if explicit_vibrato && let Some(hz) = control.vibrato_hz {
            output[2] = control.vibrato_phase.cos();
            output[3] = control.vibrato_phase.sin();
            output[4] = hz;
        }
    }
    Ok(Tensor::new(vec![1, records.len(), width], data))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_note(start: usize, length: usize) -> Note {
        serde_json::from_value(serde_json::json!({
            "start": start,
            "length": length,
            "pitch": 60.0,
            "linked_before": false,
            "linked_after": false,
        }))
        .unwrap()
    }

    #[test]
    fn phrase_ranges_splits_only_at_200_frame_gaps() {
        let notes = vec![
            test_note(100, 40),
            test_note(339, 40),
            test_note(579, 40),
        ];
        assert_eq!(phrase_ranges(&notes), vec![0..2, 2..3]);
    }

    #[test]
    fn phrase_cache_evicts_oldest_when_full() {
        let mut cache = PhraseCache::default();
        for key in 0..PHRASE_CACHE_CAPACITY as u128 {
            cache.insert(key, Arc::new(Vec::new()));
        }
        assert!(cache.get(0).is_some());
        cache.insert(PHRASE_CACHE_CAPACITY as u128, Arc::new(Vec::new()));
        assert!(cache.get(0).is_none());
        assert!(cache.get(PHRASE_CACHE_CAPACITY as u128).is_some());
    }
}
