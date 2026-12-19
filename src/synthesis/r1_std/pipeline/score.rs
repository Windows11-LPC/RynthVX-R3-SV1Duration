type NotePronunciations = Vec<Option<Result<Vec<Vec<usize>>>>>;

use super::{ensure, Result, StdBank, StdControls, StdError, StdNote, StdNoteFailure};
use std::collections::{HashMap, VecDeque};

#[derive(Clone)]
pub(super) struct Input {
    pub duration: f64,
    pub pitch: i32,
    pub text: String,
    pub owner: Option<usize>,
    pub silence: bool,
}
#[derive(Clone)]
pub(super) struct Record {
    pub input: usize,
    pub duration: f32,
    pub pitch: f32,
    pub phones: Vec<usize>,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct PhoneControl {
    pub dur_scale: f32,
    pub strength: f32,
    pub alt: u32,
    pub left_offset: Option<f32>,
    pub owner_note_start: Option<f64>,
}
impl Default for PhoneControl {
    fn default() -> Self {
        Self { dur_scale: 1.0, strength: 1.0, alt: 0, left_offset: None, owner_note_start: None }
    }
}
pub(super) fn shape_strength(strength: f32) -> f32 {
    let linear = strength.max(0.0);
    let mapped = if linear > 1.0 {
        linear * 0.375 + 0.625
    } else if linear < 1.0 {
        linear * 0.625 + 0.375
    } else {
        1.0
    };
    mapped.clamp(0.5, 1.3)
}
pub(super) struct Score {
    pub inputs: Vec<Input>,
    pub records: Vec<Record>,
    pub phones: Vec<(usize, usize)>,
    pub phone_controls: Vec<PhoneControl>,
    pub origin: f64,
    pub note_start: f64,
    pub note_failures: Vec<StdNoteFailure>,
}

fn flush(first: bool, owner: &mut Option<usize>, pending: &mut VecDeque<Vec<usize>>,
    records: &mut Vec<Record>, inputs: &[Input], notes: &[StdNote]) -> Result<()> {
    if let Some(i) = owner.take() {
        let even = inputs[i].owner.is_some_and(|n| notes[n].even_syllable_duration);
        if first {
            let phones = pending.pop_front().ok_or_else(|| StdError::Invalid("Empty R1 pending word".into()))?;
            ensure(!phones.is_empty(), "R1 word contains no phones")?;
            records.push(Record { input: i, duration: inputs[i].duration as f32,
                pitch: inputs[i].pitch as f32, phones });
        } else if even && pending.len() > 1 {
            let dur = (inputs[i].duration / pending.len() as f64) as f32;
            for phones in pending.drain(..) {
                ensure(!phones.is_empty(), "R1 word contains no phones")?;
                records.push(Record { input: i, duration: dur,
                    pitch: inputs[i].pitch as f32, phones });
            }
        } else {
            let phones: Vec<usize> = pending.drain(..).flatten().collect();
            ensure(!phones.is_empty(), "R1 word contains no phones")?;
            records.push(Record { input: i, duration: inputs[i].duration as f32,
                pitch: inputs[i].pitch as f32, phones });
        }
    }
    Ok(())
}

fn silence(i: usize, inputs: &mut [Input], records: &mut Vec<Record>, phone: usize) {
    inputs[i].silence = true;
    inputs[i].pitch = 0;
    records.push(Record { input: i, duration: inputs[i].duration as f32,
        pitch: 0., phones: vec![phone] });
}

fn failure(i: usize, message: String, inputs: &mut [Input], records: &mut Vec<Record>,
    failures: &mut Vec<StdNoteFailure>, phone: usize) {
    if let Some(note_index) = inputs[i].owner {
        failures.push(StdNoteFailure { note_index, message });
    }
    silence(i, inputs, records, phone);
}

impl Score {
    pub fn prepare(bank: &StdBank, notes: &[StdNote], controls: &StdControls) -> Result<Self> {
        ensure(!notes.is_empty() && notes.len() <= 4094, "R1 score exceeds note capacity")?;
        let note_start = notes[0].start_seconds;
        let origin = controls.request_origin_seconds.unwrap_or(note_start);
        ensure(note_start.is_finite() && origin.is_finite() && origin >= 0. && origin <= note_start
            && note_start - origin <= 3600.,
            "R1 request origin must be in its actual nonnegative leading window before the first note")?;
        let mut inputs = vec![Input { duration: 0.5, pitch: 60, text: "!sil".into(),
            owner: None, silence: true }; 2];
        let mut previous = note_start;
        for (i, n) in notes.iter().enumerate() {
            ensure(n.start_seconds.is_finite() && n.end_seconds.is_finite()
                && n.end_seconds > n.start_seconds && n.start_seconds >= previous && n.midi <= 127,
                "Invalid R1 note timing or pitch")?;
            if n.start_seconds > previous {
                inputs.push(Input { duration: n.start_seconds - previous, pitch: 0,
                    text: "!sil".into(), owner: None, silence: true });
            }
            inputs.push(Input { duration: n.end_seconds - n.start_seconds, pitch: n.midi as i32,
                // ARPAbet has no "a", so English banks sing an empty note on "aa".
                text: if !n.lyric.is_empty() { n.lyric.clone() }
                    else if bank.bank_language == crate::model::Language::English { ".aa".into() }
                    else { ".a".into() },
                owner: Some(i), silence: n.lyric == "!sil" });
            previous = n.end_seconds;
        }
        ensure(inputs.len() <= 4096, "R1 score including rests exceeds record capacity")?;
        apply_note_offsets(&mut inputs, notes, note_start, origin)?;
        let relaxed = controls.relaxed_pronunciation
            .unwrap_or(bank.bank_language == crate::model::Language::English);
        let pre_resolved = pre_resolve_english(bank, &inputs, relaxed)?;
        let mut records: Vec<Record> = Vec::new();
        let mut pending: VecDeque<Vec<usize>> = VecDeque::new();
        let mut owner: Option<usize> = None;
        let mut note_failures = Vec::new();
        let mut chain_valid = false;
        let mut last_plus = None;
        for i in 0..inputs.len() {
            let input = inputs[i].clone();
            ensure(input.duration >= 0.01 && input.duration <= 40.,
                "R1 note duration exceeds bounded constructor domain")?;
            match input.text.as_str() {
                "-" | "!con" => {
                    flush(true, &mut owner, &mut pending, &mut records, &inputs, notes)?;
                    if chain_valid {
                        let r = records.last_mut().ok_or_else(|| StdError::Invalid("Missing R1 continuation record".into()))?;
                        r.duration += input.duration as f32;
                    } else {
                        pending.clear();
                        failure(i, "No preceding syllable is available for continuation".into(),
                            &mut inputs, &mut records, &mut note_failures, bank.silence);
                    }
                }
                "+" => {
                    flush(true, &mut owner, &mut pending, &mut records, &inputs, notes)?;
                    if !chain_valid {
                        pending.clear();
                        failure(i, "No syllable is available for +".into(),
                            &mut inputs, &mut records, &mut note_failures, bank.silence);
                    } else if let Some(phones) = pending.pop_front() {
                        chain_valid = phones.iter().any(|&p| p != bank.silence);
                        inputs[i].silence = !chain_valid;
                        records.push(Record { input: i, duration: input.duration as f32,
                            pitch: input.pitch as f32, phones });
                        last_plus = Some(i);
                        if !chain_valid { pending.clear(); last_plus = None; }
                    } else {
                        failure(i, "No syllable is available for +".into(),
                            &mut inputs, &mut records, &mut note_failures, bank.silence);
                        chain_valid = false;
                        last_plus = None;
                    }
                }
                _ => {
                    flush(false, &mut owner, &mut pending, &mut records, &inputs, notes)?;
                    pending.clear();
                    last_plus = None;
                    if input.silence {
                        records.push(Record { input: i, duration: input.duration as f32,
                            pitch: input.pitch as f32, phones: vec![bank.silence] });
                        chain_valid = false;
                    } else {
                        let resolved = match &pre_resolved[i] {
                            Some(Ok(syllables)) => Ok(syllables.clone()),
                            Some(Err(error)) => Err(error.clone()),
                            None => bank.language.resolve_with_options(
                                &input.text,
                                &bank.selectors,
                                &bank.phones,
                                relaxed,
                                controls.european_pronunciation,
                            ),
                        };
                        match resolved {
                            Ok(syllables) => {
                                chain_valid = syllables.iter().flatten().any(|&p| p != bank.silence);
                                inputs[i].silence = !chain_valid;
                                pending.extend(syllables);
                                owner = Some(i);
                            }
                            Err(error @ (StdError::Invalid(_) | StdError::Unsupported(_))) => {
                                let message = match error {
                                    StdError::Unsupported(message) if message.starts_with("Unknown phoneme: ") => message,
                                    _ => format!("No pronunciation for: {}", input.text),
                                };
                                failure(i, message, &mut inputs, &mut records,
                                    &mut note_failures, bank.silence);
                                chain_valid = false;
                            }
                            Err(error) => return Err(error),
                        }
                    }
                }
            }
        }
        flush(false, &mut owner, &mut pending, &mut records, &inputs, notes)?;
        if !pending.is_empty()
            && let Some(i) = last_plus {
                if let Some(record) = records.iter_mut().find(|r| r.input == i) {
                    record.phones = vec![bank.silence];
                    record.pitch = 0.;
                }
                for input in &mut inputs[i..] {
                    input.silence = true;
                    input.pitch = 0;
                    if let Some(note_index) = input.owner {
                        note_failures.push(StdNoteFailure { note_index,
                            message: "The + sequence needs more notes".into() });
                    }
                }
            }
        let mut phones = Vec::new();
        let mut phone_controls = Vec::new();
        let mut counters: HashMap<usize, usize> = HashMap::new();
        for (r, record) in records.iter().enumerate() {
            let owner_note = inputs[record.input].owner.filter(|_| !inputs[record.input].silence);
            for p in 0..record.phones.len() {
                phones.push((r, p));
                let control = if let Some(note_idx) = owner_note {
                    let count = counters.entry(note_idx).or_default();
                    let token_idx = *count;
                    *count += 1;
                    let note = &notes[note_idx];
                    PhoneControl {
                        dur_scale: note.dur_scales.get(token_idx).copied().unwrap_or(1.0).max(0.0),
                        strength: shape_strength(note.strengths.get(token_idx).copied().unwrap_or(1.0)),
                        alt: note.alts.get(token_idx).copied().unwrap_or(0),
                        left_offset: note.left_offsets.get(token_idx).copied().flatten(),
                        owner_note_start: Some(note.start_seconds),
                    }
                } else {
                    PhoneControl::default()
                };
                phone_controls.push(control);
            }
        }
        ensure(phones.len() <= 4096, "R1 score exceeds graph phone capacity")?;
        Ok(Self { inputs, records, phones, phone_controls, origin, note_start, note_failures })
    }
    pub fn body_start(&self) -> f64 { self.note_start + (self.inputs[0].duration + self.inputs[1].duration - 1.0) }
    pub fn phone(&self, i: usize) -> usize { let (r, p) = self.phones[i]; self.records[r].phones[p] }
    pub fn context(&self, i: usize, sil: usize) -> [usize; 3] {
        [if i == 0 { sil } else { self.phone(i - 1) }, self.phone(i),
            if i + 1 == self.phones.len() { sil } else { self.phone(i + 1) }]
    }
    pub fn duration(&self, i: usize) -> f32 { self.records[self.phones[i].0].duration }
    pub fn duration_scale(&self, i: usize) -> f32 { self.phone_controls[i].dur_scale }
    pub fn strength(&self, i: usize) -> f32 { self.phone_controls[i].strength }
    pub fn alt(&self, i: usize) -> u32 { self.phone_controls[i].alt }
    pub fn left_offset(&self, i: usize) -> Option<(f32, f64)> {
        let control = self.phone_controls[i];
        control.left_offset.zip(control.owner_note_start)
    }
}

fn pre_resolve_english(
    bank: &StdBank,
    inputs: &[Input],
    relaxed: bool,
) -> Result<NotePronunciations> {
    let mut resolved = vec![None; inputs.len()];
    if bank.bank_language != crate::model::Language::English {
        return Ok(resolved);
    }
    let allow_dx = bank.selectors.contains_key("dx");
    let flush_run = |run: &mut Vec<(usize, crate::synthesis::score::pronunciation::relaxed::Word)>,
                     resolved: &mut [Option<Result<Vec<Vec<usize>>>>]| {
        if run.is_empty() {
            return;
        }
        if relaxed {
            let mut words: Vec<_> = run.iter().map(|(_, word)| crate::synthesis::score::pronunciation::relaxed::Word {
                lyrics: word.lyrics.clone(),
                beats: word.beats,
                syllables: word.syllables.clone(),
            }).collect();
            let _ = crate::synthesis::score::pronunciation::relaxed::apply_with(&mut words, allow_dx, |phone| {
                Ok(bank.selectors.get(phone).map(|&id| bank.phones[id].1.as_str()))
            });
            for ((idx, _), word) in run.drain(..).zip(words) {
                resolved[idx] = Some(super::language::Language::map_syllables(
                    &word.syllables,
                    &bank.selectors,
                    true,
                    false,
                ));
            }
        } else {
            for (idx, word) in run.drain(..) {
                resolved[idx] = Some(super::language::Language::map_syllables(
                    &word.syllables,
                    &bank.selectors,
                    true,
                    false,
                ));
            }
        }
    };
    let mut run = Vec::new();
    for (i, input) in inputs.iter().enumerate().skip(2) {
        if input.silence {
            flush_run(&mut run, &mut resolved);
            continue;
        }
        if matches!(input.text.as_str(), "-" | "!con" | "+") {
            if let Some((_, prev)) = run.last_mut() {
                prev.beats += input.duration * 2.0;
            }
            continue;
        }
        match bank.language.resolve_english_names(&input.text, &bank.selectors, &bank.phones, relaxed) {
            Ok(syllables) => run.push((
                i,
                crate::synthesis::score::pronunciation::relaxed::Word {
                    lyrics: input.text.trim().to_lowercase(),
                    beats: input.duration * 2.0,
                    syllables,
                },
            )),
            Err(err) => {
                resolved[i] = Some(Err(err));
                flush_run(&mut run, &mut resolved);
            }
        }
    }
    flush_run(&mut run, &mut resolved);
    Ok(resolved)
}

fn apply_note_offsets(inputs: &mut [Input], notes: &[StdNote], note_start: f64, origin: f64) -> Result<()> {
    for i in 2..inputs.len() {
        let Some(owner_idx) = inputs[i].owner else { continue; };
        let shift = notes[owner_idx].t_note_offset;
        ensure(shift.is_finite(), "Nonfinite R1 tNoteOffset")?;
        if shift > 0.0 {
            let delta = shift.min((inputs[i].duration - 0.01).max(0.0));
            inputs[i - 1].duration += delta;
            inputs[i].duration -= delta;
        } else if shift < 0.0 {
            let max_left = if i == 2 {
                (inputs[1].duration - 0.01).min(note_start - origin).max(0.0)
            } else {
                (inputs[i - 1].duration - 0.01).max(0.0)
            };
            let delta = (-shift).min(max_left);
            inputs[i - 1].duration -= delta;
            inputs[i].duration += delta;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_strength_matches_sv1_piecewise_clamp() {
        assert!((shape_strength(0.0) - 0.5).abs() < 1e-6);
        assert!((shape_strength(0.4) - 0.625).abs() < 1e-6);
        assert!((shape_strength(1.0) - 1.0).abs() < 1e-6);
        assert!((shape_strength(1.8) - 1.3).abs() < 1e-6);
        assert!((shape_strength(3.0) - 1.3).abs() < 1e-6);
    }

    #[test]
    fn t_note_offset_shifts_adjacent_boundaries_and_body_start() {
        let mut inputs = vec![
            Input { duration: 0.5, pitch: 60, text: "!sil".into(), owner: None, silence: true },
            Input { duration: 0.5, pitch: 60, text: "!sil".into(), owner: None, silence: true },
            Input { duration: 0.4, pitch: 60, text: "a".into(), owner: Some(0), silence: false },
            Input { duration: 0.6, pitch: 62, text: "i".into(), owner: Some(1), silence: false },
        ];
        let notes = vec![
            StdNote { start_seconds: 1.0, end_seconds: 1.4, midi: 60, lyric: "a".into(), t_note_offset: -0.1, ..Default::default() },
            StdNote { start_seconds: 1.4, end_seconds: 2.0, midi: 62, lyric: "i".into(), t_note_offset: 0.05, ..Default::default() },
        ];
        apply_note_offsets(&mut inputs, &notes, 1.0, 0.5).unwrap();
        assert!((inputs[1].duration - 0.4).abs() < 1e-9);
        assert!((inputs[2].duration - 0.55).abs() < 1e-9);
        assert!((inputs[3].duration - 0.55).abs() < 1e-9);
    }

    #[test]
    fn even_syllable_duration_controls_multi_syllable_record_splitting() {
        let inputs = vec![Input { duration: 0.9, pitch: 60, text: "hello world".into(), owner: Some(0), silence: false }];
        let mut even_notes = vec![StdNote { start_seconds: 0.0, end_seconds: 0.9, midi: 60, lyric: "hello world".into(), even_syllable_duration: true, ..Default::default() }];
        let mut owner = Some(0);
        let mut pending = VecDeque::from(vec![vec![1, 2], vec![3, 4], vec![5]]);
        let mut even_records = Vec::new();
        flush(false, &mut owner, &mut pending, &mut even_records, &inputs, &even_notes).unwrap();
        assert_eq!(even_records.len(), 3);
        assert!((even_records[0].duration - 0.3).abs() < 1e-6);

        even_notes[0].even_syllable_duration = false;
        let mut owner = Some(0);
        let mut pending = VecDeque::from(vec![vec![1, 2], vec![3, 4], vec![5]]);
        let mut merged_records = Vec::new();
        flush(false, &mut owner, &mut pending, &mut merged_records, &inputs, &even_notes).unwrap();
        assert_eq!(merged_records.len(), 1);
        assert_eq!(merged_records[0].phones, vec![1, 2, 3, 4, 5]);
        assert!((merged_records[0].duration - 0.9).abs() < 1e-6);
    }
}
