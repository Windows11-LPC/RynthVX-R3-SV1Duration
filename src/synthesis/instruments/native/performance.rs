use super::super::{Entry, InstrumentSettings};
use super::{
    Result,
    archive::Archive,
    auxiliary, optional_performance,
    render::PROGRAMS,
    score::{self, Note, Record},
    tensor::Tensor,
};
use std::sync::{Arc, atomic::AtomicBool};

pub(super) fn prepare(
    settings: &InstrumentSettings,
    entry: &Entry,
    auxiliary: Option<&Arc<Archive>>,
    notes: &mut [Note],
    records: &[Record],
    explicit_vibrato: bool,
    cancel: Arc<AtomicBool>,
) -> Result<Tensor> {
    if settings.local_performance {
        return optional_performance::prepare(entry, notes, records, explicit_vibrato, &cancel);
    }

    let auxiliary = auxiliary.ok_or("Instrument auxiliary model is not installed")?;
    let embedded =
        auxiliary::embedding(settings, entry, auxiliary, notes, records, cancel.clone())?;
    let automatic: Vec<_> = notes
        .iter()
        .map(|note| note.automatic_articulations)
        .collect();
    if automatic.iter().any(|selected| *selected) {
        super::rewrite::articulate(
            entry,
            auxiliary,
            notes,
            records,
            &embedded,
            &automatic,
            cancel.clone(),
        )?;
    }
    auxiliary::execute(
        auxiliary,
        PROGRAMS[1],
        vec![
            (800, auxiliary::timing_input(entry, notes, records, &embedded)?),
            (810, score::timing_seeds(notes, records, explicit_vibrato)),
        ],
        820,
        cancel,
    )
}
