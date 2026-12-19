use super::VoiceNote;

const VOICES: usize = 8;
const BEAM: usize = 100;
const ATTACK_WINDOW: f64 = 0.03;
const NEW_VOICE_COST: f64 = 41.8;

#[derive(Clone)]
pub(super) struct State {
    pub cost: f64,
    last: [Option<usize>; VOICES],
    mean_pitch: [f64; VOICES],
    mean_duration: [f64; VOICES],
    parent: usize,
    voice: usize,
}

#[derive(Clone, Copy)]
struct Trace {
    parent: usize,
    voice: usize,
}

fn recent_voices(
    notes: &[VoiceNote],
    history: &[Vec<Trace>],
    index: usize,
    first: usize,
    mut state: usize,
) -> [bool; VOICES] {
    let mut recent = [false; VOICES];
    // Attacks are reordered by pitch within 30 ms. Use the prefix maximum
    // history range rather than stopping at the first distant attack.
    for position in (first..index).rev() {
        let trace = history[position][state];
        if (notes[position].start - notes[index].start).abs() <= ATTACK_WINDOW {
            recent[trace.voice] = true;
        }
        state = trace.parent;
    }
    recent
}

fn transition(state: &State, notes: &[VoiceNote], index: usize, voice: usize) -> f64 {
    let Some(previous) = state.last[voice] else {
        return NEW_VOICE_COST;
    };
    let note = notes[index];
    let previous = notes[previous];
    let gap = note.start - previous.end;
    if gap > 5.0 {
        return NEW_VOICE_COST;
    }
    let gap_cost = if gap >= 0.0 {
        (gap / 0.54 + 1.0).ln()
    } else if note.end <= previous.end {
        1000.0
    } else {
        gap * gap * 2000.0
    };
    let pitch_distance = if gap <= 1.0 {
        (note.pitch - previous.pitch).abs()
    } else {
        (note.pitch - state.mean_pitch[voice]).abs()
    };
    let duration_cost =
        ((note.end - note.start - state.mean_duration[voice]).abs() / 0.93 + 1.0).ln();
    duration_cost + (pitch_distance / 10.2) * (pitch_distance / 10.2) + gap_cost
}

fn extend(state: &State, notes: &[VoiceNote], index: usize, voice: usize, parent: usize) -> State {
    let note = notes[index];
    let mut next = state.clone();
    next.parent = parent;
    next.voice = voice;
    if state.last[voice].is_some() {
        next.mean_pitch[voice] = note.pitch * 0.11 + (1.0 - 0.11) * state.mean_pitch[voice];
        next.mean_duration[voice] =
            (1.0 - 0.46) * state.mean_duration[voice] + 0.46 * (note.end - note.start);
    } else {
        next.mean_pitch[voice] = note.pitch;
        next.mean_duration[voice] = note.end - note.start;
    }
    next.last[voice] = Some(index);
    next
}

fn crossing_cost(state: &State) -> f64 {
    let mut previous = None;
    let mut cost = 0.0;
    for voice in 0..VOICES {
        if state.last[voice].is_none() {
            continue;
        }
        if let Some(previous) = previous
            && state.mean_pitch[previous] < state.mean_pitch[voice]
        {
            cost += 0.01;
        }
        previous = Some(voice);
    }
    cost
}

pub(super) fn assign(input: &[VoiceNote]) -> Vec<usize> {
    if input.is_empty() {
        return Vec::new();
    }
    let mut order: Vec<_> = (0..input.len()).collect();
    order.sort_by(|&left, &right| input[left].start.total_cmp(&input[right].start));
    let mut first = 0;
    while first < order.len() {
        let mut end = first + 1;
        while end < order.len()
            && input[order[end]].start - input[order[first]].start <= ATTACK_WINDOW
        {
            end += 1;
        }
        order[first..end].sort_by(|&left, &right| {
            (input[left].pitch as f32)
                .round()
                .total_cmp(&(input[right].pitch as f32).round())
        });
        first = end;
    }
    let notes: Vec<_> = order
        .iter()
        .map(|&index| VoiceNote {
            pitch: f64::from((input[index].pitch as f32).round()),
            ..input[index]
        })
        .collect();
    let mut latest = f64::NEG_INFINITY;
    let prefix_maximum: Vec<_> = notes
        .iter()
        .map(|note| {
            latest = latest.max(note.start);
            latest
        })
        .collect();
    let empty = State {
        cost: 0.0,
        last: [None; VOICES],
        mean_pitch: [0.0; VOICES],
        mean_duration: [0.0; VOICES],
        parent: 0,
        voice: 0,
    };
    let mut states: Vec<_> = (0..VOICES)
        .map(|voice| extend(&empty, &notes, 0, voice, 0))
        .collect();
    let mut history = vec![
        (0..VOICES)
            .map(|voice| Trace { parent: 0, voice })
            .collect::<Vec<_>>(),
    ];
    for index in 1..notes.len() {
        let cutoff = notes[index].start - ATTACK_WINDOW - 1e-9;
        let first_recent = prefix_maximum[..index].partition_point(|&start| start < cutoff);
        let mut candidates = Vec::with_capacity(states.len() * VOICES);
        for (parent, state) in states.iter().enumerate() {
            let recent = recent_voices(&notes, &history, index, first_recent, parent);
            // Native emits established voices first, then unused voices.
            for initialized in [true, false] {
                for (voice, &recent) in recent.iter().enumerate() {
                    if state.last[voice].is_some() != initialized {
                        continue;
                    }
                    let mut next = extend(state, &notes, index, voice, parent);
                    let mut added = transition(state, &notes, index, voice);
                    if initialized && recent {
                        added += 100.0;
                    }
                    next.cost += added;
                    next.cost += crossing_cost(&next);
                    candidates.push(next);
                }
            }
        }
        if candidates.len() > BEAM {
            super::shortlist::retain(&mut candidates, BEAM);
        }
        history.push(
            candidates
                .iter()
                .map(|state| Trace {
                    parent: state.parent,
                    voice: state.voice,
                })
                .collect(),
        );
        states = candidates;
    }
    let mut selected = 0;
    for index in 1..states.len() {
        if states[index].cost < states[selected].cost {
            selected = index;
        }
    }
    let mut assignments = vec![0; notes.len()];
    for index in (0..notes.len()).rev() {
        let trace = history[index][selected];
        assignments[order[index]] = trace.voice;
        selected = trace.parent;
    }
    let used: Vec<_> = (0..VOICES)
        .filter(|voice| assignments.contains(voice))
        .collect();
    for voice in &mut assignments {
        *voice = used
            .iter()
            .position(|used| used == voice)
            .expect("assigned voice");
    }
    assignments
}
