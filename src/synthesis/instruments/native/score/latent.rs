use super::super::{Result, stream::buffer::slice, tensor::Tensor};
use super::{Note, Record, clock_seeds, expand_range, note_to_row, segments};
use std::{collections::HashMap, ops::Range};

/// Note-level data is retained; frame features are materialized only as the stream asks for them.
pub(crate) struct Features {
    notes: Vec<Note>,
    records: Vec<Record>,
    segments: Vec<(usize, usize, usize, u32)>,
    note_to_row: Vec<usize>,
    linked_ranges: Vec<(usize, usize)>,
    encoded: Tensor,
    timing: Tensor,
    seeds: Tensor,
    dynamics: Option<Vec<f32>>,
    frames: usize,
    players: usize,
    explicit_vibrato: bool,
}

impl Features {
    pub fn new(
        notes: Vec<Note>,
        records: Vec<Record>,
        encoded: Tensor,
        timing: Tensor,
        frames: usize,
        players: usize,
        explicit_vibrato: bool,
    ) -> Self {
        let seeds = clock_seeds(&notes, frames, 7, 4);
        let dynamics = dynamics_curve(&notes, frames);
        let note_to_row = note_to_row(notes.len(), &records);
        let segments = segments(&notes, frames);
        let linked_ranges = notes
            .iter()
            .filter(|n| n.linked_before && n.linked_after)
            .map(|n| (n.start / 4, (n.start + n.length) / 4))
            .collect();
        Self {
            notes,
            records,
            segments,
            note_to_row,
            linked_ranges,
            encoded,
            timing,
            seeds,
            dynamics,
            frames,
            players,
            explicit_vibrato,
        }
    }

    pub fn shapes(&self, win_frames: usize) -> HashMap<u32, Vec<usize>> {
        HashMap::from([
            (400, vec![1, win_frames, 518]),
            (
                410,
                vec![
                    1,
                    win_frames / 4,
                    if self.explicit_vibrato { 3 } else { 2 },
                ],
            ),
            (411, vec![1, win_frames / 4, 4]),
        ])
    }

    pub fn read(&self, tag: u32, range: Range<usize>, conditioning_pitch: &[f32]) -> Result<Tensor> {
        match tag {
            411 => slice(&self.seeds, range),
            410 => {
                let width = if self.explicit_vibrato { 3 } else { 2 };
                let mut data = vec![0.; range.len() * width];
                for row in data.chunks_mut(width) {
                    row[0] = 0.5;
                }
                let first_linked = self
                    .linked_ranges
                    .partition_point(|&(_, end)| end <= range.start);
                for &(start, stop) in &self.linked_ranges[first_linked..] {
                    if start >= range.end {
                        break;
                    }
                    let begin = start.max(range.start);
                    let end = stop.min(range.end);
                    for frame in begin..end {
                        data[(frame - range.start) * width] =
                            super::super::naturalness::timbre(self.players);
                    }
                }
                // Field 29: the per-note dynamics curve, averaged over the four frames of each row
                // (field 68 stays zero).
                if let Some(curve) = &self.dynamics {
                    for (row, index) in range.clone().enumerate() {
                        let sum: f32 = (index * 4..index * 4 + 4)
                            .map(|frame| curve[frame.min(curve.len() - 1)])
                            .sum();
                        data[row * width + 1] = sum / 4.;
                    }
                }
                Ok(Tensor::new(vec![1, range.len(), width], data))
            }
            400 => {
                let encoded = expand_range(&self.encoded, &self.records, range.clone());
                let mut data = vec![0.; range.len() * 518];
                for (row, &p) in conditioning_pitch.iter().enumerate() {
                    data[row * 518..row * 518 + 512]
                        .copy_from_slice(&encoded.data[row * 512..(row + 1) * 512]);
                    data[row * 518 + 512] = 0.5;
                    data[row * 518 + 515] = p;
                }
                let first_seg = self
                    .segments
                    .partition_point(|&(_, end, _, _)| end <= range.start);
                for &(begin, end, index, context) in &self.segments[first_seg..] {
                    if begin >= range.end {
                        break;
                    }
                    let row = self.note_to_row[index];
                    let end = end.min(self.frames);
                    for frame in begin.max(range.start)..end.min(range.end) {
                        let at = (frame - range.start) * 518;
                        data[at + 512] = self.notes[index].dynamic;
                        data[at + 513] = self.timing.get(row * self.timing.shape[2] + 1);
                        if context == 0 {
                            data[at + 514] = 1.;
                            data[at + 516] = (frame - begin) as f32;
                            data[at + 517] = (end - frame - 1) as f32;
                        }
                    }
                }
                Ok(Tensor::new(vec![1, range.len(), 518], data))
            }
            _ => Err("Unknown instrument latent input".into()),
        }
    }
}

/// Frame values of every note's dynamics curve (later notes overwrite overlapping frames); `None` without curves.
fn dynamics_curve(notes: &[Note], frames: usize) -> Option<Vec<f32>> {
    if frames == 0 || notes.iter().all(|note| note.dynamics_curve.is_empty()) {
        return None;
    }
    let mut curve = vec![0.; frames];
    for note in notes {
        for (offset, value) in note.dynamics_curve.iter().enumerate() {
            if let Some(slot) = curve.get_mut(note.start + offset) {
                *slot = *value;
            }
        }
    }
    Some(curve)
}
