use super::{
    Arc, Archive, AtomicBool, Graph, Note, Ordering, PROGRAMS, PhaseCursor, PitchAssembler,
    PitchFeatures, Program, Range, Result, STAGE4_BLOCK, Tensor, WAVE_WARMUP_FRAMES, id,
};

enum Source {
    Stream(Box<Graph>),
    Eager(Tensor),
}

pub(super) struct PitchStream {
    source: Source,
    features: PitchFeatures,
    assembler: PitchAssembler,
    raw_span: Range<usize>,
    prepared_end: usize,
    phase_cursor: Option<PhaseCursor>,
    pub s4_begin: usize,
    pub s4_lead: usize,
    pub pitch: Vec<f32>,
    pub display_midi: Vec<f32>,
    pub conditioning_pitch: Vec<f32>,
    pub phase_buf: Vec<f32>,
}

impl PitchStream {
    /// Retain the complete native island horizon, but evaluate its graph only as
    /// the waveform requests pitch. Future islands must not delay first audio.
    #[expect(
        clippy::too_many_arguments,
        reason = "Independent native pitch inputs and clocks"
    )]
    pub(super) fn new(
        main: &Arc<Archive>,
        notes: &[Note],
        features: &PitchFeatures,
        total_frames: usize,
        segment: Range<usize>,
        ambient: u32,
        explicit_phase: bool,
        cancel: Arc<AtomicBool>,
    ) -> Result<Self> {
        let mut first =
            notes.partition_point(|note| note.start + note.length + 100 <= segment.start);
        if first == notes.len() {
            return Err("Instrument pitch island has no notes".into());
        }
        while first > 0
            && notes[first]
                .start
                .saturating_sub(notes[first - 1].start + notes[first - 1].length)
                <= 200
        {
            first -= 1;
        }
        let mut last = first + 1;
        while last < notes.len()
            && notes[last]
                .start
                .saturating_sub(notes[last - 1].start + notes[last - 1].length)
                <= 200
        {
            last += 1;
        }
        // Native 73380 uses note islands; 4fdb0:50848-50853 sets the raw
        // length to last-note end minus island start plus 120.
        let (features, raw_span) = features.island(first..last)?;
        let raw_frames = features.frames() - raw_span.start;
        let full_audio_begin = notes[first].start.saturating_sub(100);
        let prepared_begin = warm_begin(full_audio_begin);
        let full_audio_end =
            (notes[last - 1].start + notes[last - 1].length + 100).min(total_frames);
        let prepared_end = raw_span
            .end
            .max((full_audio_end + WAVE_WARMUP_FRAMES).min(total_frames));
        let mut assembler =
            PitchAssembler::new(notes[first..last].to_vec(), prepared_end, prepared_begin);
        if prepared_begin < raw_span.start {
            assembler.push_raw(&Tensor::new(
                vec![1, raw_span.start - prepared_begin, 1],
                vec![f32::NAN; raw_span.start - prepared_begin],
            ));
        }
        let program = Program::new(main.clone(), id(PROGRAMS[4]), cancel.clone())?;
        let source = if program.stream_profiles.is_empty() {
            let mut program = program;
            Source::Eager(
                program
                    .run(
                        vec![
                            (200, features.read(200, raw_span.clone())?),
                            (201, features.read(201, raw_span.clone())?),
                        ],
                        &[],
                    )?
                    .remove(&210)
                    .ok_or("Instrument pitch output absent")?,
            )
        } else {
            Source::Stream(Box::new(Graph::new(
                program,
                &features.shapes(raw_frames),
                &[210],
                STAGE4_BLOCK,
                true,
                cancel,
            )?))
        };
        Ok(Self {
            source,
            features,
            assembler,
            raw_span,
            prepared_end,
            phase_cursor: explicit_phase.then(|| PhaseCursor::new(ambient)),
            s4_begin: prepared_begin,
            s4_lead: warm_begin(segment.start) - prepared_begin,
            pitch: Vec::new(),
            display_midi: Vec::new(),
            conditioning_pitch: Vec::new(),
            phase_buf: Vec::new(),
        })
    }

    pub(super) fn set_cancel(&mut self, cancel: Arc<AtomicBool>) {
        if let Source::Stream(graph) = &mut self.source {
            graph.set_cancel(cancel);
        }
    }

    pub(super) fn ensure_s5(
        &mut self,
        local_end: usize,
        tone: &[f32],
        cancel: &AtomicBool,
    ) -> Result<()> {
        let target = (self.s4_lead + local_end).min(self.prepared_end - self.s4_begin);
        if target <= self.pitch.len() {
            return Ok(());
        }
        // Pitch smoothing reads three future raw frames. The graph itself
        // derives all additional network context from its full island geometry.
        let raw_end = self.assembler.required_raw_end(
            (self.s4_begin + target + 3).min(self.prepared_end),
        );
        while self.assembler.raw_len() < raw_end - self.s4_begin {
            if cancel.load(Ordering::Acquire) {
                return Err("Instrument pitch cancelled".into());
            }
            let begin = self.s4_begin + self.assembler.raw_len();
            let end = (begin + STAGE4_BLOCK).min(raw_end).min(self.raw_span.end);
            let raw = if begin < self.raw_span.end {
                let local = begin - self.raw_span.start..end - self.raw_span.start;
                match &mut self.source {
                    Source::Stream(graph) => {
                        let features = &self.features;
                        let raw_begin = self.raw_span.start;
                        let mut input = |tag, range: Range<usize>| {
                            features.read(tag, raw_begin + range.start..raw_begin + range.end)
                        };
                        let raw = graph.read(210, local, &mut input)?;
                        graph.release_consumed();
                        raw
                    }
                    Source::Eager(raw) => super::slice(raw, local)?,
                }
            } else {
                Tensor::new(vec![1, raw_end - begin, 1], vec![f32::NAN; raw_end - begin])
            };
            self.assembler.push_raw(&raw);
        }
        let previous = self.pitch.len();
        self.assembler.assemble_until(target, &mut self.pitch, &mut self.display_midi);
        self.conditioning_pitch
            .extend(
                self.pitch[previous..]
                    .iter()
                    .enumerate()
                    .map(|(index, &value)| {
                        if tone.is_empty() {
                            value
                        } else {
                            value * tone[(self.s4_begin + previous + index).min(tone.len() - 1)]
                        }
                    }),
            );
        if let Some(cursor) = &mut self.phase_cursor {
            cursor.advance(&self.pitch[previous..], &mut self.phase_buf);
        }
        Ok(())
    }
}

fn warm_begin(start: usize) -> usize {
    start.saturating_sub(WAVE_WARMUP_FRAMES) & !3
}
