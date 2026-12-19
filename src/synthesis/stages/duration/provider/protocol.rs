use crate::synthesis::{
    score::{PhoneSource, PreparedPhrase},
    voice::{PreparedTree, Result, resource_phone_symbol},
};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct Request<'a> {
    version: u32,
    records: Vec<Record<'a>>,
    notes: Vec<NoteKind>,
    source: Vec<SourceNote<'a>>,
    phone_sources: &'a [Vec<Option<PhoneSource>>],
    seeds: &'a [u32],
    consonant_duration: f32,
}
#[derive(Serialize)]
struct NotePitch {
    pitch: f32,
}
#[derive(Serialize)]
struct Record<'a> {
    frame_seconds: f64,
    seconds: f64,
    note: NotePitch,
    pitch_offset: f32,
    phones: Vec<Phone<'a>>,
}
#[derive(Serialize)]
struct Phone<'a> {
    language: &'a str,
    token: &'a str,
    unified_phone_index: usize,
    language_index: usize,
    source_class: Option<&'a str>,
    used_silence_fallback: bool,
    onset_offset_seconds: Option<f64>,
}
#[derive(Serialize)]
struct NoteKind {
    kind: u32,
}
#[derive(Serialize)]
struct SourcePhone<'a> {
    symbol: &'a str,
    class: &'a str,
    language: &'a str,
    xsampa: bool,
}
#[derive(Serialize)]
struct SourceNote<'a> {
    duration_seconds: f64,
    pitch: f32,
    kind: u32,
    parts: u32,
    part_index: u32,
    source_note_id: Option<u64>,
    phones: Vec<SourcePhone<'a>>,
}

pub(super) fn request<'a>(
    tree: &'a PreparedTree,
    phrase: &'a PreparedPhrase,
    seeds: &'a [u32],
    consonant_duration: f32,
) -> Result<Request<'a>> {
    let records = phrase
        .records
        .iter()
        .map(|record| {
            let (frame_seconds, seconds) = record.timing()?;
            let phones = record
                .phones
                .iter()
                .map(|phone| {
                    let resolved =
                        tree.resolve_phone_alphabet(&phone.language, &phone.token, phone.xsampa)?;
                    Ok(Phone {
                        language: &phone.language,
                        token: &phone.token,
                        unified_phone_index: resolved.unified_phone_index,
                        language_index: resolved.language_index,
                        source_class: resolved.source_class,
                        used_silence_fallback: resolved.used_silence_fallback,
                        onset_offset_seconds: phone.onset_offset_seconds,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(Record {
                frame_seconds,
                seconds,
                note: NotePitch {
                    pitch: record.note.pitch,
                },
                pitch_offset: record.pitch_offset,
                phones,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let source = phrase
        .provider_source
        .iter()
        .map(|note| {
            let phones = note
                .phones
                .iter()
                .map(|phone| {
                    let resolved =
                        tree.resolve_phone_alphabet(&phone.language, &phone.token, phone.xsampa)?;
                    Ok(SourcePhone {
                        symbol: resource_phone_symbol(&phone.token)
                            .or(phone.display_token.as_deref())
                            .unwrap_or(&phone.token),
                        class: resolved.source_class.unwrap_or("unknown"),
                        language: &phone.language,
                        xsampa: phone.xsampa,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(SourceNote {
                duration_seconds: note.duration_seconds,
                pitch: note.pitch,
                kind: note.kind,
                parts: note.parts,
                part_index: note.part_index,
                source_note_id: note.source_note_id,
                phones,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Request {
        version: 1,
        records,
        notes: phrase
            .notes
            .iter()
            .map(|note| NoteKind { kind: note.kind })
            .collect(),
        source,
        phone_sources: &phrase.phone_sources,
        seeds,
        consonant_duration,
    })
}
