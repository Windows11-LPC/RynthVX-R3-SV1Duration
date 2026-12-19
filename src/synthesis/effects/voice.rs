use super::{Configuration, Processor, floating_point, room::Room};
mod controls;

pub(crate) fn encode_center(value: f32) -> [f32; 4] {
    #[cfg(target_arch = "x86_64")]
    let inverse = unsafe {
        use std::arch::x86_64::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
        _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(1.0)))
    };
    #[cfg(not(target_arch = "x86_64"))]
    let inverse = 1.0_f32;
    let factor = (inverse * -0.5) * (inverse * inverse - 3.0);
    [value, 0.0, value * factor, 0.0]
}

pub(crate) fn encode_stereo(value: [f32; 2]) -> [f32; 4] {
    let center = (value[0] + value[1]) * 0.5;
    let mut encoded = encode_center(center);
    encoded[1] = (value[1] - value[0]) * 0.5;
    encoded
}

pub struct VoiceProcessor {
    room: Option<(Room, Room)>,
    primary: Processor,
    aspiration: Processor,
    threshold: Option<f32>,
}
impl VoiceProcessor {
    pub fn new(configuration: &Configuration) -> Self {
        let mut aspiration = configuration.clone();
        aspiration.reverb = None;
        Self {
            room: configuration
                .room
                .map(|p| (Room::new(p, true), Room::new(p, false))),
            primary: Processor::new(configuration),
            aspiration: Processor::new(&aspiration),
            threshold: configuration.compressor.map(|p| p.threshold),
        }
    }
    pub(crate) fn process_encoded(
        &mut self,
        primary: &mut [[f32; 4]],
        aspiration: &mut [[f32; 4]],
    ) -> super::analysis::Analysis {
        assert_eq!(primary.len(), aspiration.len());
        let _environment = floating_point::Guard::enter();
        self.prepare(primary, aspiration);
        let analysis = self.primary.process_monitored(primary);
        self.aspiration.process(aspiration);
        analysis
    }

    pub(crate) fn process_live(&mut self, primary: &mut [[f32; 4]], aspiration: &mut [[f32; 4]], monitor: impl FnOnce(&[[f32; 4]])) -> Option<super::analysis::CompressorMeter> {
        let _environment = floating_point::Guard::enter();
        self.prepare(primary, aspiration);
        monitor(primary);
        self.primary.process(primary);
        self.aspiration.process(aspiration);
        self.primary.compressor_meter()
    }

    fn prepare(&mut self, primary: &mut [[f32; 4]], aspiration: &mut [[f32; 4]]) {
        if let Some((room, air)) = &mut self.room {
            room.process(primary);
            air.process(aspiration);
        }
        if let Some(threshold) = self.threshold {
            let difference = self.aspiration.input_level() - self.primary.input_level();
            self.primary.set_threshold(threshold);
            self.aspiration.set_threshold(difference + threshold);
        }
    }

    pub fn decode_components(&self, primary: [f32; 4], aspiration: [f32; 4]) -> ([f32; 2], [f32; 2]) {
        let decode = |v: [f32; 4]| {
            let z = if self.room.is_some() {
                v[3] * 0.5
            } else {
                v[3] * 0.0
            };
            let second = z + v[2] * 0.0;
            [second + (-v[1] + v[0]), second + (v[1] + v[0])]
        };
        (decode(primary), decode(aspiration))
    }

    pub fn decode(&self, primary: [f32; 4], aspiration: [f32; 4]) -> [f32; 2] {
        let (p, a) = self.decode_components(primary, aspiration);
        [p[0] + a[0], p[1] + a[1]]
    }
}
