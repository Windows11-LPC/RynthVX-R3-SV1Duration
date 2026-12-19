use super::{Microphones, Result};
use crate::synthesis::instruments::rooms::{self, hall::{Hall, MICROPHONE_NAMES}};
use std::{collections::VecDeque, path::Path, sync::atomic::{AtomicBool, Ordering}};

pub(crate) enum RoomStream { Recorded(Microphones), Spatial(Box<Spatial>) }

enum Slot {
    Hall(usize),
    Close(usize),
}

pub(crate) struct Spatial {
    hall: Hall,
    close: Option<Microphones>,
    slots: Vec<Slot>,
    pending: VecDeque<[f32; 7]>,
    close_pending: Vec<VecDeque<f32>>,
    close_complete: bool,
    emitted: usize,
    members: usize,
    layout: Vec<Vec<(usize, usize)>>,
}

impl RoomStream {
    pub fn new(
        path: &Path,
        mic_names: &[String],
        room: &str,
        pack: Option<&Path>,
        accept: bool,
        groups: &[usize],
    ) -> Result<Self> {
        let mut sorted = mic_names.to_vec();
        sorted.sort();
        if sorted.windows(2).any(|w| w[0] == w[1]) {
            return Err("Duplicate instrument microphone".into());
        }
        let resources = pack.map(rooms::load).transpose()?;
        let hall = resources
            .as_ref()
            .and_then(|p| p.room(room))
            .is_some_and(|r| r.microphones.iter().any(|m| m.responses.iter().any(|r| r.channels == 0)));
        if !hall {
            return Microphones::from_room(path, &sorted, Some(room), pack, accept).map(Self::Recorded);
        }
        let resources = resources.unwrap();
        let program = resources.program(room)?;
        let center: [f64; 2] = program.values(0x109, &[2])?.try_into().unwrap();
        let mut positions = Vec::new();
        let mut layout: Vec<Vec<(usize, usize)>> = Vec::new();
        for (group, &members) in groups.iter().enumerate() {
            for (member, position) in Hall::positions(center, members)?.into_iter().enumerate() {
                let lane = if let Some(i) = positions.iter().position(|p| *p == position) {
                    i
                } else {
                    positions.push(position);
                    layout.push(Vec::new());
                    positions.len() - 1
                };
                layout[lane].push((group, member));
            }
        }
        let members = positions.len();
        let hall = Hall::new(program, &positions)?;
        let mut close_names = Vec::new();
        let mut slots = Vec::with_capacity(sorted.len());
        for name in &sorted {
            if name.starts_with("Close") {
                slots.push(Slot::Close(close_names.len()));
                close_names.push(name.clone());
            } else {
                let index = MICROPHONE_NAMES
                    .iter()
                    .position(|n| n == name)
                    .ok_or_else(|| format!("Hall microphone {name} absent"))?;
                slots.push(Slot::Hall(index));
            }
        }
        let close = if close_names.is_empty() {
            None
        } else {
            Some(Microphones::from_room(path, &close_names, None, None, accept)?)
        };
        let close_pending = vec![VecDeque::new(); close_names.len()];
        Ok(Self::Spatial(Box::new(Spatial {
            hall,
            close,
            slots,
            pending: VecDeque::new(),
            close_pending,
            close_complete: false,
            emitted: 0,
            members,
            layout,
        })))
    }

    pub fn spatial(&self) -> bool {
        matches!(self, Self::Spatial(_))
    }

    pub fn layout(&self) -> Vec<Vec<(usize, usize)>> {
        match self {
            Self::Spatial(p) => p.layout.clone(),
            Self::Recorded(_) => Vec::new(),
        }
    }

    pub fn feed(
        &mut self,
        input: &[Vec<[f32; 4]>],
        frames: usize,
        last: bool,
        cancel: &AtomicBool,
        emit: &mut impl FnMut(usize, Vec<Vec<f32>>) -> Result<()>,
    ) -> Result<()> {
        match self {
            Self::Recorded(p) => {
                p.feed_mixed(input.first().ok_or("Instrument mix has no sources")?, last, cancel, emit)
            }
            Self::Spatial(p) => p.feed(input, frames, last, cancel, emit),
        }
    }
}

impl Spatial {
    fn publish(&mut self, emit: &mut impl FnMut(usize, Vec<Vec<f32>>) -> Result<()>) -> Result<()> {
        let close_ready = self.close_pending.first().map_or(usize::MAX, VecDeque::len);
        let count = if self.close.is_none() || self.close_complete {
            self.hall_pending_len()
        } else {
            self.hall_pending_len().min(close_ready)
        };
        if count == 0 {
            return Ok(());
        }
        let mut stems = vec![Vec::with_capacity(count); self.slots.len()];
        for _ in 0..count {
            let hall = self.pending.pop_front().unwrap();
            let close_samples: Vec<f32> = self
                .close_pending
                .iter_mut()
                .map(|queue| queue.pop_front().unwrap_or(0.0))
                .collect();
            for (slot, dst) in self.slots.iter().zip(&mut stems) {
                dst.push(match *slot {
                    Slot::Hall(i) => hall[i],
                    Slot::Close(i) => close_samples[i],
                });
            }
        }
        emit(self.emitted, stems)?;
        self.emitted += count;
        Ok(())
    }

    fn hall_pending_len(&self) -> usize {
        self.pending.len()
    }

    fn feed(
        &mut self,
        input: &[Vec<[f32; 4]>],
        frames: usize,
        last: bool,
        cancel: &AtomicBool,
        emit: &mut impl FnMut(usize, Vec<Vec<f32>>) -> Result<()>,
    ) -> Result<()> {
        if cancel.load(Ordering::Acquire) {
            return Err("Instrument mix cancelled".into());
        }
        self.pending.extend(self.hall.process_microphones(input, frames)?);
        if let Some(close) = &mut self.close {
            let mut sum = vec![[0f32; 4]; frames];
            for member in input {
                for (dst, src) in sum.iter_mut().zip(member) {
                    for c in 0..4 {
                        dst[c] += src[c];
                    }
                }
            }
            close.feed_mixed(&sum, last, cancel, &mut |_, stems| {
                for (dst, src) in self.close_pending.iter_mut().zip(stems) {
                    dst.extend(src);
                }
                Ok(())
            })?;
        }
        self.close_complete = last;
        self.publish(emit)?;
        if last {
            let zeros = vec![vec![[0f32; 4]; 256]; self.members];
            let mut tail = 0;
            while !self.hall.settled() || self.close_pending.iter().any(|q| !q.is_empty()) {
                if cancel.load(Ordering::Acquire) {
                    return Err("Instrument mix cancelled".into());
                }
                self.pending.extend(self.hall.process_microphones(&zeros, 256)?);
                self.publish(emit)?;
                tail += 256;
                if tail > 48000 * 60 {
                    return Err("Hall feedback did not settle".into());
                }
            }
        }
        Ok(())
    }
}
