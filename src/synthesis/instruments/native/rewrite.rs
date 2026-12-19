use super::super::{Entry, InstrumentSettings};
use super::{
    Result,
    archive::Archive,
    auxiliary,
    score::{self, Note, Record},
    tensor::Tensor,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Debug, serde::Serialize)]
pub struct Prediction {
    pub index: usize,
    pub articulations: Option<Vec<String>>,
    pub dynamic: Option<f32>,
}

pub(super) fn articulate(
    entry: &Entry,
    aux: &Arc<Archive>,
    notes: &mut [Note],
    records: &[Record],
    embedded: &Tensor,
    selected: &[bool],
    cancel: Arc<AtomicBool>,
) -> Result<()> {
    let seeds = score::record_seeds(notes, records, 0);
    let output = auxiliary::execute(
        aux,
        "707be5f834616c3a08bedbeaec271d29",
        vec![(600, embedded.clone()), (610, seeds)],
        620,
        cancel,
    )?;
    let channels = super::super::articulation::Vocabularies::AUXILIARY_CHANNELS;
    if output.shape != [1, records.len(), channels] {
        return Err("Instrument articulation output shape".into());
    }
    let table = &entry.articulations.auxiliary;
    for (row, record) in records.iter().enumerate() {
        let Some(index) = record.note.filter(|i| selected[*i]) else {
            continue;
        };
        let mut names = Vec::new();
        for &(channel, id, value) in table {
            let prediction = output.get(row * channels + channel);
            if !prediction.is_finite() {
                return Err("Nonfinite instrument articulation prediction".into());
            }
            if prediction.round() == value {
                names.push(
                    super::super::articulation::name(id)
                        .ok_or_else(|| {
                            format!("Unsupported generated instrument articulation {id}")
                        })?
                        .to_owned(),
                );
            }
        }
        notes[index].articulations = names;
    }
    Ok(())
}

pub fn predict(
    settings: &InstrumentSettings,
    entry: &Entry,
    mut notes: Vec<Note>,
    selected: &[bool],
    articulation: bool,
    dynamics: bool,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<Prediction>> {
    if selected.len() != notes.len() || !selected.iter().any(|v| *v) || !(articulation || dynamics)
    {
        return Err("No instrument notes selected for rewrite".into());
    }
    score::validate(&notes)?;
    score::assign_performance_origins(&mut notes);
    let voices = score::partition(&mut notes);
    let mut predictions = Vec::new();
    for (voice_index, voice) in voices.into_iter().enumerate() {
        let chosen: Vec<_> = voice.iter().map(|&index| selected[index]).collect();
        if !chosen.iter().any(|selected| *selected) {
            continue;
        }
        let input = voice.iter().map(|&index| {
            let mut note = notes[index].clone();
            note.apply_member_seed(voice_index as u32, 0);
            note
        }).collect();
        for mut prediction in predict_voice(
            settings,
            entry,
            input,
            &chosen,
            articulation,
            dynamics,
            cancel.clone(),
        )? {
            prediction.index = voice[prediction.index];
            predictions.push(prediction);
        }
    }
    predictions.sort_by_key(|prediction| prediction.index);
    Ok(predictions)
}

fn predict_voice(
    settings: &InstrumentSettings,
    entry: &Entry,
    mut notes: Vec<Note>,
    selected: &[bool],
    articulation: bool,
    dynamics: bool,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<Prediction>> {
    let records = score::records(&notes)?;
    if settings.local_performance {
        for (index, note) in notes.iter_mut().enumerate() {
            note.automatic_articulations = articulation && selected[index];
            note.automatic_dynamics = dynamics && selected[index];
        }
        let timing = super::optional_performance::prepare(
            entry,
            &mut notes,
            &records,
            entry.explicit_vibrato,
            &cancel,
        )?;
        return Ok(records
            .iter()
            .enumerate()
            .filter_map(|(row, record)| {
                let index = record.note.filter(|index| selected[*index])?;
                Some(Prediction {
                    index,
                    articulations: articulation.then(|| notes[index].articulations.clone()),
                    dynamic: dynamics.then(|| timing.get(row * timing.shape[2])),
                })
            })
            .collect());
    }
    let aux = auxiliary::open(entry, settings.accept_any_v4_signature)?;
    let embedded = auxiliary::embedding(settings, entry, &aux, &notes, &records, cancel.clone())?;
    if articulation {
        articulate(
            entry,
            &aux,
            &mut notes,
            &records,
            &embedded,
            selected,
            cancel.clone(),
        )?;
    }
    let timing = if dynamics {
        let input = auxiliary::timing_input(entry, &notes, &records, &embedded)?;
        let seeds = score::record_seeds(&notes, &records, 1);
        let output = auxiliary::execute(
            &aux,
            "6d673c66a228e5d47c9a714619edef29",
            vec![(800, input), (810, seeds)],
            820,
            cancel.clone(),
        )?;
        if output.shape != [1, records.len(), 2] {
            return Err("Instrument dynamics output shape".into());
        }
        Some(output)
    } else {
        None
    };
    if cancel.load(Ordering::Relaxed) {
        return Err("Instrument rewrite cancelled".into());
    }
    let mut result = Vec::new();
    for (row, record) in records.iter().enumerate() {
        let Some(index) = record.note.filter(|i| selected[*i]) else {
            continue;
        };
        let dynamic = timing.as_ref().map(|t| t.get(row * 2));
        if dynamic.is_some_and(|d| !d.is_finite() || !(0.0..=1.0).contains(&d)) {
            return Err("Invalid instrument dynamics prediction".into());
        }
        result.push(Prediction {
            index,
            articulations: articulation.then(|| notes[index].articulations.clone()),
            dynamic,
        });
    }
    Ok(result)
}
