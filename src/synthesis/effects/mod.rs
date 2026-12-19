pub mod analysis;
pub mod compressor;
mod configuration;
pub mod equalizer;
pub(crate) mod floating_point;
pub mod reverb;
pub mod room;
pub mod voice;
pub use configuration::Configuration;

pub struct Processor {
    equalizer: Vec<equalizer::Filter>,
    compressor: Option<compressor::Compressor>,
    reverb: Option<reverb::Reverb>,
    analyzer: Option<analysis::Analyzer>,
}

impl Processor {
    pub fn new(configuration: &Configuration) -> Self {
        let mut filters = configuration.equalizer.map(Vec::from).unwrap_or_default();
        filters.sort_by(|a, b| {
            (a.gain >= 1.0)
                .cmp(&(b.gain >= 1.0))
                .then_with(|| a.quality().total_cmp(&b.quality()))
        });
        Self {
            equalizer: filters
                .into_iter()
                .map(|p| equalizer::Filter::new(p, 48000))
                .collect(),
            compressor: configuration
                .compressor
                .map(|p| compressor::Compressor::new(p, 48000)),
            reverb: configuration.reverb.map(reverb::Reverb::new),
            analyzer: None,
        }
    }

    pub fn process(&mut self, frames: &mut [[f32; 4]]) {
        for filter in &mut self.equalizer {
            filter.process(frames);
        }
        if let Some(compressor) = &mut self.compressor {
            compressor.process(frames);
        }
        if let Some(reverb) = &mut self.reverb {
            reverb.process(frames);
        }
    }

    pub(crate) fn process_monitored(&mut self, frames: &mut [[f32; 4]]) -> analysis::Analysis {
        let spectrum = self
            .analyzer
            .get_or_insert_with(Default::default)
            .spectrum(frames);
        for filter in &mut self.equalizer {
            filter.process(frames);
        }
        let input_db = analysis::level(frames);
        if let Some(compressor) = &mut self.compressor {
            compressor.process(frames);
        }
        let meter = self.compressor_meter().unwrap_or(analysis::CompressorMeter {
            input_db,
            gain_db: 0.0,
        });
        if let Some(reverb) = &mut self.reverb {
            reverb.process(frames);
        }
        analysis::Analysis {
            spectrum,
            input_db: meter.input_db,
            gain_db: meter.gain_db,
        }
    }

    fn input_level(&self) -> f32 {
        self.compressor
            .as_ref()
            .map_or(-50.0, compressor::Compressor::input_level)
    }

    pub(crate) fn compressor_meter(&self) -> Option<analysis::CompressorMeter> {
        self.compressor.as_ref().map(compressor::Compressor::meter)
    }

    pub(crate) fn can_update(&self, configuration: &Configuration) -> bool {
        (!self.equalizer.is_empty()) == configuration.equalizer.is_some()
            && self.compressor.is_some() == configuration.compressor.is_some()
            && self.reverb.is_some() == configuration.reverb.is_some()
    }

    pub(crate) fn set_parameters(&mut self, configuration: &Configuration) {
        if let Some(mut filters) = configuration.equalizer {
            filters.sort_by(|a, b| {
                (a.gain >= 1.0)
                    .cmp(&(b.gain >= 1.0))
                    .then_with(|| a.quality().total_cmp(&b.quality()))
            });
            for (filter, parameters) in self.equalizer.iter_mut().zip(filters) {
                filter.set_parameters(parameters);
            }
        }
        if let (Some(compressor), Some(parameters)) =
            (&mut self.compressor, configuration.compressor)
        {
            compressor.set_parameters(parameters);
        }
        if let (Some(reverb), Some(parameters)) = (&mut self.reverb, configuration.reverb) {
            reverb.set_parameters(parameters);
        }
    }

    pub(crate) fn update_stages(&mut self, configuration: &Configuration, prepared: &mut Self) {
        if (!self.equalizer.is_empty()) != configuration.equalizer.is_some() {
            std::mem::swap(&mut self.equalizer, &mut prepared.equalizer);
        }
        if self.compressor.is_some() != configuration.compressor.is_some() {
            std::mem::swap(&mut self.compressor, &mut prepared.compressor);
        }
        if self.reverb.is_some() != configuration.reverb.is_some() {
            std::mem::swap(&mut self.reverb, &mut prepared.reverb);
        }
    }

    pub(crate) fn reset(&mut self) {
        for filter in &mut self.equalizer {
            filter.reset();
        }
        if let Some(compressor) = &mut self.compressor {
            compressor.reset();
        }
        if let Some(reverb) = &mut self.reverb {
            reverb.reset();
        }
    }

    fn set_threshold(&mut self, threshold: f32) {
        if let Some(compressor) = &mut self.compressor {
            compressor.set_threshold(threshold);
        }
    }
}
