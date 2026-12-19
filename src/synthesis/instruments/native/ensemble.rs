use super::super::{EffectiveNote, Entry, InstrumentSettings};
use super::{Result, archive::Archive, render, score::Note, wave_stream::WaveStream};
use std::{
    collections::VecDeque,
    ops::Range,
    sync::{Arc, atomic::AtomicBool},
};

struct Member {
    stream: WaveStream,
    pending: VecDeque<f32>,
    complete: bool,
    player: usize,
}
pub struct EnsembleStream {
    members: Vec<Member>,
    published: usize,
    pub(crate) frames: usize,
    pub(crate) eval_begin: usize,
    players: usize,
}

mod spread;
use spread::offsets as pitch_offsets;

pub(crate) struct PreparedGroup {
    pub main: Arc<Archive>,
    pub wave_archive: Arc<Archive>,
    pub members: Vec<render::PreparedMember>,
    pub frames: usize,
    pub players: usize,
    pub controls: Vec<EffectiveNote>,
}

/// Display metadata uses exactly the same voice partition and ensemble offsets as preparation.
pub(crate) fn display_notes(
    values: &[serde_json::Value], players: usize,
) -> Result<Vec<Vec<super::super::pitch::DisplayNote>>> {
    let mut notes = values.iter().cloned().map(serde_json::from_value)
        .collect::<std::result::Result<Vec<Note>, _>>().map_err(|error| error.to_string())?;
    let mut result = Vec::new();
    for (voice_index, voice) in super::score::partition(&mut notes).into_iter().enumerate() {
        let input = voice.iter().map(|&index| notes[index].clone()).collect::<Vec<_>>();
        for member in 0..players {
            let offsets = if players > 1 { pitch_offsets(&input, voice_index as u32 * 100 + member as u32)? }
                else { vec![0.0; input.len()] };
            result.push(input.iter().zip(offsets).map(|(note, offset)| {
                let compiled = if players > 1 { (f64::from(note.pitch as f32) + offset) as f32 }
                    else { note.pitch as f32 };
                super::super::pitch::DisplayNote { start: note.start, length: note.length,
                    compiled, restored: note.pitch + offset }
            }).collect());
        }
    }
    Ok(result)
}

pub(crate) fn preview_pitch(
    group: &PreparedGroup,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<Vec<f32>>> {
    super::compute::map(&group.members, cancel.clone(), |member| {
        render::preview_pitch(member, &group.main, cancel.clone())
    })
}

pub(crate) fn prepare_group(
    settings: &InstrumentSettings,
    entry: &Entry,
    notes: Vec<serde_json::Value>,
    ambient: u32,
    players: usize,
    cancel: Arc<AtomicBool>,
    waveform: Option<&std::path::Path>,
) -> Result<PreparedGroup> {
    if !(1..=128).contains(&players) {
        return Err("Invalid instrument player count".into());
    }
    let mut notes = notes
        .into_iter()
        .map(serde_json::from_value)
        .collect::<std::result::Result<Vec<Note>, _>>()
        .map_err(|e| format!("Instrument score: {e}"))?;
    super::score::validate(&notes)?;
    super::score::assign_performance_origins(&mut notes);
    let voices = super::score::partition(&mut notes);
    let frames = notes
        .iter()
        .map(|note| note.start + note.length)
        .max()
        .expect("validated notes")
        + 100;
    let main = super::archive::Archive::open(&entry.main, settings.accept_any_v4_signature)?;
    let auxiliary = if settings.local_performance {
        None
    } else {
        Some(super::auxiliary::open(
            entry,
            settings.accept_any_v4_signature,
        )?)
    };
    let wave_archive = match waveform {
        Some(path) => super::open_waveform(path, settings.accept_any_v4_signature)?,
        None => main.clone(),
    };
    let indices: Vec<_> = (0..voices.len() * players).collect();
    // Dispatch member preparation in parallel, retaining one stream state per member.
    let prepared = super::compute::map(&indices, cancel.clone(), |&index| {
        let member = index % players;
        let voice_index = index / players;
        let voice = &voices[voice_index];
        let mut input: Vec<_> = voice.iter().map(|&index| notes[index].clone()).collect();
        if players > 1 {
            let offsets = pitch_offsets(&input, voice_index as u32 * 100 + member as u32)?;
            for (note, offset) in input.iter_mut().zip(offsets) {
                note.pitch = ((note.pitch as f32 as f64 + offset) as f32) as f64;
            }
        }
        for note in &mut input {
            note.apply_member_seed(voice_index as u32, member as u32);
        }
        render::prepare_member_inputs(
            settings,
            entry,
            input,
            ambient.wrapping_add((member as u32).wrapping_mul(3)),
            players,
            cancel.clone(),
            &main,
            auxiliary.as_ref(),
            frames,
        )
    })?;
    let mut controls = notes.iter().map(|note| EffectiveNote {
        id: note.id,
        dynamic: note.dynamic,
        articulations: note.articulations.clone(),
        vibrato_hz: note.vibrato_hz,
        vibrato_phase: note.vibrato_phase,
    }).collect::<Vec<_>>();
    for (voice, member) in voices.iter().zip(prepared.iter().step_by(players)) {
        for (&index, control) in voice.iter().zip(&member.controls) {
            controls[index] = control.clone();
        }
    }
    Ok(PreparedGroup {
        main,
        wave_archive,
        members: prepared,
        frames,
        players,
        controls,
    })
}

pub(crate) fn start_window(
    main: Arc<Archive>,
    wave_archive: Arc<Archive>,
    prepared: &[render::PreparedMember],
    tone: &[f32],
    eval_window: Range<usize>,
    cancel: Arc<AtomicBool>,
) -> Result<EnsembleStream> {
    let frames = prepared.first().map_or(0, |m| m.frames);
    let players = prepared.first().map_or(1, |member| member.players);
    let indices: Vec<_> = (0..prepared.len()).collect();
    let members = super::compute::map(&indices, cancel.clone(), |&index| {
        let member = &prepared[index];
        if member.frames != frames {
            return Err("Instrument member frame clocks disagree".into());
        }
        let stream = render::build_member_stream(
            member,
            tone,
            eval_window.clone(),
            cancel.clone(),
            main.clone(),
            wave_archive.clone(),
        )?;
        Ok(Member {
            stream,
            pending: VecDeque::new(),
            complete: false,
            player: index % players,
        })
    })?;
    Ok(EnsembleStream {
        members,
        published: 0,
        frames,
        eval_begin: eval_window.start,
        players,
    })
}

impl EnsembleStream {
    pub fn ready(&self) -> usize {
        self.eval_begin * 240 + self.published
    }

    pub fn advance(
        &mut self,
        cancel: Arc<AtomicBool>,
        emit: &mut impl FnMut(usize, Vec<f32>) -> Result<()>,
    ) -> Result<bool> {
        self.advance_with_pitch(cancel, emit, &mut |_, _, _| Ok(()))
    }

    pub fn advance_with_pitch(
        &mut self,
        cancel: Arc<AtomicBool>,
        emit: &mut impl FnMut(usize, Vec<f32>) -> Result<()>,
        emit_pitch: &mut impl FnMut(usize, usize, &[f32]) -> Result<()>,
    ) -> Result<bool> {
        let count = self.players;
        let ready = self
            .members
            .iter()
            .filter(|m| !m.complete)
            .map(|m| m.stream.ready())
            .min();
        let published = self.published;
        // The native advance method (94f10) also dispatches a parallel range.
        // Advance the least-ready members together; members ahead of that clock
        // wait so pending PCM stays bounded even across silence boundaries.
        super::compute::map_mut(&mut self.members, cancel.clone(), |_, member| {
            if member.complete || Some(member.stream.ready()) != ready {
                return Ok(());
            }
            member.complete = member.stream.advance(cancel.clone(), &mut |at, data| {
                if at != published + member.pending.len() / 8 {
                    return Err("Discontinuous instrument member stream".into());
                }
                member.pending.extend(data);
                Ok(())
            })?;
            Ok(())
        })?;
        for (index, member) in self.members.iter_mut().enumerate() {
            let (at, new_pitch) = member.stream.take_new_pitch();
            if !new_pitch.is_empty() {
                emit_pitch(index, at, new_pitch)?;
            }
        }
        let available = self
            .members
            .iter()
            .map(|m| m.pending.len() / 8)
            .min()
            .unwrap_or(0);
        if available > 0 {
            let mut output = vec![0.0; available * 8 * count];
            for frame in 0..available {
                for member in &mut self.members {
                    let begin = (frame * count + member.player) * 8;
                    for destination in &mut output[begin..begin + 8] {
                        *destination += member.pending.pop_front().unwrap();
                    }
                }
            }
            emit(self.published, output)?;
            self.published += available;
        }
        let complete = self.members.iter().all(|m| m.complete);
        if complete && self.members.iter().any(|m| !m.pending.is_empty()) {
            return Err("Instrument member source lengths disagree".into());
        }
        Ok(complete)
    }
}
