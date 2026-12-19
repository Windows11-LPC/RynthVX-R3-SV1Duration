mod monitor;
mod meter;
use super::TrackGains;
use crate::synthesis::effects::{Configuration, voice::VoiceProcessor};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

pub(crate) const BLOCK_FRAMES: usize = 128;

/// Immutable dry-voice cache, including explicit silence and genuinely pending input.
pub(crate) trait VoiceInput: Send + Sync {
    fn end_frame(&self) -> usize;
    fn fill(&self, start: usize, primary: &mut [[f32; 4]], aspiration: &mut [[f32; 4]]) -> usize;
}

struct Control {
    configuration: Configuration,
    replacement: Option<Box<VoiceProcessor>>,
}

struct Dsp {
    configuration: Configuration,
    processor: Box<VoiceProcessor>,
    cursor: Option<usize>,
}

struct Shared {
    input: Mutex<Arc<dyn VoiceInput>>,
    end_frame: AtomicUsize,
    control: Mutex<Control>,
    dsp: Mutex<Dsp>,
    monitor: monitor::Monitor,
    meter: meter::History,
}

/// Playback owns a continuous DSP state; editing publishes parameters separately from export.
#[derive(Clone)]
pub(crate) struct VoiceEffects {
    pub track_id: u64,
    pub pan_layout: super::ChannelLayout,
    shared: Arc<Shared>,
    pub gains: [f32; 2],
    pub live_gains: Option<Arc<TrackGains>>,
}

impl VoiceEffects {
    pub fn new(
        track_id: u64,
        configuration: Configuration,
        input: Arc<dyn VoiceInput>,
        gains: [f32; 2],
    ) -> Self {
        Self {
            track_id,
            pan_layout: super::ChannelLayout::Mono,
            gains,
            live_gains: None,
            shared: Arc::new(Shared {
                monitor: monitor::Monitor::default(),
                meter: meter::History::default(),
                end_frame: AtomicUsize::new(input.end_frame()),
                input: Mutex::new(input),
                dsp: Mutex::new(Dsp {
                    processor: Box::new(VoiceProcessor::new(&configuration)),
                    configuration: configuration.clone(),
                    cursor: None,
                }),
                control: Mutex::new(Control {
                    configuration,
                    replacement: None,
                }),
            }),
        }
    }

    pub fn spectrum(
        &self,
    ) -> Option<Arc<[f32; crate::synthesis::effects::analysis::SPECTRUM_BINS]>> {
        self.shared.monitor.spectrum()
    }

    pub fn compressor_history(&self, start: i64, end: i64) -> Option<Vec<(f64, crate::synthesis::effects::analysis::CompressorMeter)>> {
        self.shared.meter.range(start, end)
    }

    pub fn key(&self) -> usize {
        Arc::as_ptr(&self.shared) as usize
    }

    pub fn configure(&self, configuration: &Configuration) {
        let Ok(mut control) = self.shared.control.lock() else {
            return;
        };
        if control.configuration == *configuration {
            return;
        }
        let previous = &control.configuration;
        if previous.room.is_some() != configuration.room.is_some()
            || previous.equalizer.is_some() != configuration.equalizer.is_some()
            || previous.compressor.is_some() != configuration.compressor.is_some()
            || previous.reverb.is_some() != configuration.reverb.is_some()
        {
            // Allocate changed stages on the editor thread, never in the output callback.
            control.replacement = Some(Box::new(VoiceProcessor::new(configuration)));
        }
        control.configuration = configuration.clone();
    }

    pub fn publish(&self, input: Arc<dyn VoiceInput>) {
        self.shared
            .end_frame
            .store(input.end_frame(), Ordering::Release);
        if let Ok(mut current) = self.shared.input.lock() {
            *current = input;
        }
    }

    pub fn input(&self) -> Option<Arc<dyn VoiceInput>> {
        self.shared
            .input
            .try_lock()
            .ok()
            .map(|input| Arc::clone(&input))
    }

    pub fn end_frame(&self) -> usize {
        self.shared.end_frame.load(Ordering::Acquire)
    }

    pub fn process(
        &self,
        input: &dyn VoiceInput,
        start: usize,
        output: &mut [[f32; 2]; BLOCK_FRAMES],
    ) -> Option<(usize, Option<Box<VoiceProcessor>>)> {
        self.process_internal(input, start, output, None)
    }

    pub(crate) fn process_components(
        &self,
        input: &dyn VoiceInput,
        start: usize,
        primary_out: &mut [[f32; 2]; BLOCK_FRAMES],
        aspiration_out: &mut [[f32; 2]; BLOCK_FRAMES],
    ) -> Option<(usize, Option<Box<VoiceProcessor>>)> {
        self.process_internal(input, start, primary_out, Some(aspiration_out))
    }

    fn process_internal(
        &self,
        input: &dyn VoiceInput,
        start: usize,
        output: &mut [[f32; 2]; BLOCK_FRAMES],
        mut aspiration_out: Option<&mut [[f32; 2]; BLOCK_FRAMES]>,
    ) -> Option<(usize, Option<Box<VoiceProcessor>>)> {
        let count = input.end_frame().saturating_sub(start).min(BLOCK_FRAMES);
        if count == 0 {
            return Some((0, None));
        }
        let mut primary = [[0.0; 4]; BLOCK_FRAMES];
        let mut aspiration = [[0.0; 4]; BLOCK_FRAMES];
        let ready = input.fill(start, &mut primary[..count], &mut aspiration[..count]);
        if ready == 0 {
            return Some((0, None));
        }
        // Only the output callback owns DSP processing. UI updates use the separate control lock.
        let mut dsp = self.shared.dsp.try_lock().ok()?;
        let mut retired = None;
        if let Ok(mut control) = self.shared.control.try_lock() {
            if dsp.configuration != control.configuration {
                if !dsp.processor.can_update(&control.configuration) {
                    let mut replacement = control.replacement.take()?;
                    dsp.processor
                        .update_stages(&control.configuration, &mut replacement);
                    retired = Some(replacement);
                }
                dsp.processor.set_parameters(&control.configuration);
                dsp.configuration = control.configuration.clone();
            }
            if retired.is_none() {
                retired = control.replacement.take();
            }
        }
        if dsp.cursor != Some(start) {
            dsp.processor.reset();
            self.shared.monitor.reset();
            self.shared.meter.reset();
        }
        let meter = dsp.processor
            .process_live(&mut primary[..ready], &mut aspiration[..ready], |input| {
                self.shared.monitor.push(input)
            });
        if let Some(meter) = meter {
            self.shared.meter.push(start + ready, meter);
        }
        for index in 0..ready {
            if let Some(asp) = aspiration_out.as_deref_mut() {
                let (p, a) = dsp
                    .processor
                    .decode_components(primary[index], aspiration[index]);
                output[index] = p;
                asp[index] = a;
            } else {
                output[index] = dsp.processor.decode(primary[index], aspiration[index]);
            }
        }
        dsp.cursor = Some(start + ready);
        Some((ready, retired))
    }
}
