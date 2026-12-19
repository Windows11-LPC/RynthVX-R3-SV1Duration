use super::{ResolvedNote, NoteInput, Phone};
use crate::synthesis::voice::{PreparedTree, Result};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Marker { Syllable, Sustain }

pub fn spelling(lyrics: &str) -> &str {
    lyrics.trim().strip_prefix(['\'', '’']).unwrap_or(lyrics.trim())
}
pub(super) fn marker(lyrics: &str) -> Option<Marker> {
    match spelling(lyrics) {
        "+" | "＋" => Some(Marker::Syllable),
        "-" | "ー" => Some(Marker::Sustain),
        _ => None,
    }
}
pub(super) fn direct(lyrics: &str) -> Option<&str> {
    let word = spelling(lyrics);
    word.strip_prefix('.').or_else(|| {
        (matches!(word, "br" | "cl" | "vf") || numbered_breath(word)).then_some(word)
    })
}
pub(in crate::synthesis::score) fn numbered_breath(word:&str)->bool {
    ["brl", "br"].iter().any(|prefix| word.strip_prefix(prefix)
        .and_then(|tail| tail.as_bytes().first()).is_some_and(|b| matches!(b, b'1'..=b'9')))
}
fn fail(row: &mut ResolvedNote, message: impl Into<String>) {
    row.error = Some(message.into());
    row.kind = 1;
    row.syllables = vec![vec!["sil".into()]];
    row.vietnamese.clear();
}
fn adjacent(notes: &[&NoteInput], rows: &[ResolvedNote], left: usize, right: usize) -> bool {
    notes[left].onset.0.checked_add(notes[left].duration) == Some(notes[right].onset.0)
        && rows[left].language == rows[right].language
}

/// A syllable carried to a following '+' note: phones, dictionary alphabet,
/// dictionary fallback and Vietnamese syllable metadata.
type PendingSyllable = (Vec<Phone>, Option<bool>, bool, Option<crate::synthesis::score::vietnamese::Syllable>);

pub(super) fn distribute(notes: &[&NoteInput], rows: &mut [ResolvedNote], tree: &PreparedTree, frontend: &super::LyricFrontend, default_language: crate::model::Language) -> Result<()> {

    let mut pending: std::collections::VecDeque<PendingSyllable> = std::collections::VecDeque::new();
    let mut previous_tail: Option<Vec<Phone>> = None;
    let mut previous_tail_alphabet=None;
    let mut previous_tail_vietnamese = None;
    let mut previous_fallback=false;
    let mut previous_tail_owner:Option<usize>=None;
    for index in 0..rows.len() {
        let linked = index > 0 && adjacent(notes, rows, index-1, index);
        if !linked { pending.clear(); previous_tail = None; previous_tail_owner=None;previous_tail_alphabet=None; previous_tail_vietnamese = None; }
        let reattack = notes[index].lyrics.trim().starts_with(['\'', '’']);
        match marker(&notes[index].lyrics) {
            Some(Marker::Syllable) => {
                if let Some((syllable,alphabet,fallback,metadata)) = pending.pop_front() {
                    rows[index].syllables = vec![syllable];
                    rows[index].vietnamese = metadata.into_iter().map(Some).collect();
                    rows[index].dictionary_fallback=fallback;
                    rows[index].dictionary_alphabet=alphabet;
                    if let Some(xsampa)=alphabet {rows[index].xsampa=xsampa;}
                } else if reattack {
                    rows[index].syllables=vec![Vec::new()];rows[index].kind=0;rows[index].error=None;
                } else { fail(&mut rows[index], "The preceding lyrics have no syllable left to distribute"); }
            }
            Some(Marker::Sustain) => {
                if !linked {
                    fail(&mut rows[index],"A sustain note lacks a connected preceding note");

                    rows[index].placeholder_language=Some(default_language);
                }
                else {

                    if reattack && let (Some(owner),Some(tail))=(previous_tail_owner,previous_tail.as_ref())
                        && let Some(last)=rows[owner].syllables.last_mut() {
                            last.truncate(last.len().saturating_sub(tail.len().saturating_sub(1)));
                        }
                    rows[index].syllables = if reattack {
                        vec![previous_tail.clone().unwrap_or_else(||vec!["a".into()])]
                    } else {vec![Vec::new()]};
                    rows[index].kind = if reattack {0} else {2};
                    if reattack {
                        rows[index].vietnamese = previous_tail_vietnamese.into_iter().map(Some).collect();
                        rows[index].dictionary_alphabet=previous_tail_alphabet;
                        rows[index].dictionary_fallback=previous_fallback;
                        if let Some(xsampa)=previous_tail_alphabet {rows[index].xsampa=xsampa;}
                    }
                    rows[index].error = None;
                }
            }
            None => {
                pending.clear();
                if reattack && spelling(&notes[index].lyrics).is_empty() {
                    rows[index].syllables=vec![Vec::new()];rows[index].kind=0;rows[index].error=None;
                }
                let mut end = index+1;
                while end < rows.len() && adjacent(notes, rows, end-1, end)
                    && marker(&notes[end].lyrics).is_some() { end+=1; }
                let pluses = (index+1..end).filter(|&i| marker(&notes[i].lyrics)==Some(Marker::Syllable)).count();
                if pluses > 0 {
                    super::codas::allocate_tail(&mut rows[index].syllables, pluses);
                }
                if pluses > 0 && rows[index].syllables.len()>1 {
                    let remaining = rows[index].syllables.split_off(1);
                    let metadata = if rows[index].vietnamese.len() > 1 {
                        rows[index].vietnamese.split_off(1)
                    } else {
                        Vec::new()
                    };
                    let alphabet = rows[index].dictionary_alphabet;
                    let fallback = rows[index].dictionary_fallback;
                    pending.extend(remaining.into_iter().enumerate().map(|(part, syllable)| {
                        (syllable, alphabet, fallback, metadata.get(part).copied().flatten())
                    }));
                }
            }
        }
        if reattack && rows[index].kind == 0
            && let Some(first) = rows[index].syllables.first_mut() { first.insert(0,"cl".into()); }
        if rows[index].kind != 2 && rows[index].error.is_none() {
            validate(&mut rows[index],tree,frontend)?;
            if rows[index].error.is_some() {previous_tail=None;previous_tail_owner=None;previous_tail_alphabet=None;previous_tail_vietnamese=None;pending.clear();}
            else {
                let phones:Vec<_>=rows[index].syllables.iter().flatten().cloned().collect();
                for (i,token) in phones.iter().enumerate() {
                    let class=match token {
                        Phone::Stock(s)=>frontend.phone_class(rows[index].language,s,tree)?,
                        Phone::Selected(p)=>tree.resolve_phone_alphabet(&p.language,&p.token,p.xsampa)?.source_class,
                    };
                    if matches!(class,Some("vowel"|"diphthong")) {
                        previous_tail=Some(phones[i..].to_vec());
                        previous_tail_alphabet=rows[index].dictionary_alphabet;
                        previous_tail_vietnamese=rows[index].vietnamese.last().copied().flatten();
                        previous_fallback=rows[index].dictionary_fallback;
                        previous_tail_owner=Some(index);
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn validate(row:&mut ResolvedNote,tree:&PreparedTree,frontend:&super::LyricFrontend)->Result<()> {
    if row.kind==2 || row.error.is_some() {return Ok(());}
    for token in row.syllables.iter().flatten() {
        let Phone::Stock(token)=token else {continue};
        if frontend.converting() {frontend.phone_class(row.language,token,tree)?;continue;}
        if frontend.resolve_token(row.language,token,tree)?.used_silence_fallback {
            if frontend.unmapped_phone_class(row.language,token)?.is_some() {

                continue;
            }

            if row.syllables.len()==1 && row.syllables[0].len()==1 && numbered_breath(token) {
                row.kind=1;return Ok(());
            }
            let error=format!("Unsupported phoneme: {token}");fail(row,error);return Ok(());
        }
    }
    if row.syllables.iter().all(Vec::is_empty) {fail(row,"Lyrics contain no synthesizable phonemes");}
    Ok(())
}
