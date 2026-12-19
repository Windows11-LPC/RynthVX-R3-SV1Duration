use crate::synthesis::voice::Result;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Vibrato {
    onset: f64,
    fade_in: f64,
    fade_out: f64,
    depth: f64,
    frequency: f64,
    phase: f64,
}

impl Vibrato {
    /// `read` resolves R2 voice defaults, so only the phase can be unset.
    pub(crate) fn new(
        read: impl Fn(&str) -> Result<Option<f64>>,
        minimum_fade: f64,
    ) -> Result<Self> {
        let read = |name: &str| read(name).map(Option::unwrap_or_default);
        Ok(Self {
            onset: read("tF0VbrStart")?.max(0.0),
            fade_in: read("tF0VbrLeft")?.max(minimum_fade),
            fade_out: read("tF0VbrRight")?.max(minimum_fade),
            depth: read("dF0Vbr")?,
            frequency: read("fF0Vbr")?,
            phase: read("pF0Vbr")?,
        })
    }

    pub(crate) fn sample(self, elapsed: f64, remaining: f64, envelope: f64) -> Option<f64> {
        let time = elapsed - self.onset;
        if time < 0.0 || remaining <= 0.0 {
            return None;
        }
        let fade = |time: f64, width: f64| {
            if width > 0.0 {
                (time / width).clamp(0.0, 1.0)
            } else {
                1.0
            }
        };
        let amplitude = fade(time, self.fade_in).min(fade(remaining, self.fade_out));
        let phase = std::f64::consts::TAU * self.frequency * time + self.phase;
        Some(0.5 * self.depth * envelope * amplitude * phase.sin())
    }
}
