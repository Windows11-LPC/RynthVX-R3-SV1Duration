//! Track parameter control series for instruments.
//! The curve plus the track base value is sampled every 1/80 quarter from one quarter before the
//! first note to one quarter after the last, rounded to f32 and clamped to the parameter range;
//! frames then interpolate linearly in seconds between those samples.
use crate::model::{Automation, TimeAxis};
use serde::Serialize;

const QUARTER: i64 = 705_600_000;
const STEP: usize = (QUARTER / 80) as usize;

#[derive(Clone, Serialize)]
pub(super) struct Series(Vec<(f64, f32)>);

impl Series {
    /// `span` is the group-local blick range of the rendered notes; `offset` maps it to the timeline.
    pub fn sample(curve: Option<&Automation>, base: f32, range: (f32, f32), span: Option<(i64, i64)>,
        time: &TimeAxis, offset: i64) -> Self {
        let Some((first, last)) = span else { return Self(Vec::new()) };
        Self((first - QUARTER..last + QUARTER).step_by(STEP).map(|position| {
            let value = curve.map_or(0., |c| c.sample_handled(position, 0.));
            let value = (f64::from(value) + f64::from(base)) as f32;
            let value = if range.0 > value { range.0 } else { range.1.min(value) };
            (time.seconds_at(position + offset), value)
        }).collect())
    }

    pub fn at(&self, seconds: f64) -> f32 {
        let points = &self.0;
        let (Some(&(start, first)), Some(&(end, last))) = (points.first(), points.last()) else { return 0. };
        if seconds < start || points.len() == 1 { return first; }
        if seconds > end { return last; }
        let index = points.partition_point(|p| p.0 <= seconds).clamp(1, points.len() - 1);
        let ((t0, y0), (t1, y1)) = (points[index - 1], points[index]);
        (f64::from(y1 - y0) * (seconds - t0) / (t1 - t0) + f64::from(y0)) as f32
    }
}
