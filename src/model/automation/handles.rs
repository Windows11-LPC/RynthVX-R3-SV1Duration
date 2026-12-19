//! Automation curve handles: `curveHandles` is a flat `[blick, ratio, offset, ...]` array that bends
//! the non-cubic segment starting at the point with that blick.
use super::Automation;
use serde_json::Value;
use std::collections::BTreeMap;

impl Automation {
    /// Handles keyed by point blick; entries without a matching point or with |offset| < 1e-4 are dropped.
    pub fn handles(&self) -> BTreeMap<i64, (f32, f32)> {
        let Some(values) = self.extra.get("curveHandles").and_then(Value::as_array) else {
            return BTreeMap::new();
        };
        values
            .as_chunks::<3>().0.iter()
            .filter_map(|h| Some((h[0].as_i64()?, (h[1].as_f64()? as f32, h[2].as_f64()? as f32))))
            .filter(|(blick, (_, offset))| offset.abs() >= 0.0001 && self.points.binary_search_by_key(blick, |p| p.0).is_ok())
            .collect()
    }

    /// Like `sample`, but honours curve handles on linear segments (and on cubic curves of two points).
    pub fn sample_handled(&self, position: i64, default: f32) -> f32 {
        let handles = self.handles();
        let n = self.points.len();
        let right = self.points.partition_point(|p| p.0 < position);
        if handles.is_empty() || n == 0 || right == 0 || right == n || self.mode == "cosine"
            || (self.mode == "cubic" && n > 2) || position == self.points[right].0
        {
            return self.sample(position, default);
        }
        let (x0, y0) = self.points[right - 1];
        let (x1, y1) = self.points[right];
        let (y0, y1) = (y0 as f32, y1 as f32);
        let Some(&(ratio, offset)) = handles.get(&x0) else {
            return self.sample(position, default);
        };
        let (ratio, offset) = (f64::from(ratio), f64::from(offset));
        let (start, end) = (x0 as f64, x1 as f64);
        let middle = (x1 - x0) as f64 * ratio + start;
        let raised = f64::from(y1 - y0) * ratio + f64::from(y0) + offset;
        let (left, right_span) = (middle - start, end - middle);
        let (slope0, slope1) = ((raised - f64::from(y0)) / left, (f64::from(y1) - raised) / right_span);
        let tangent = if slope0 != 0. && slope1 != 0. && (slope0 > 0.) == (slope1 > 0.) {
            (right_span * 3. + left * 3.) / ((right_span + right_span + left) / slope0 + (left + left + right_span) / slope1)
        } else {
            0.
        };
        let (from, to, a, b, ma, mb) = if middle < position as f64 {
            (middle, end, raised, f64::from(y1), tangent, slope1)
        } else {
            (start, middle, f64::from(y0), raised, slope0, tangent)
        };
        let span = to - from;
        let t = (position as f64 - from) / span;
        let (t2, t3) = (t * t, t * t * t);
        ((t3 - (t2 + t2) + t) * span * ma
            + ((t3 + t3) - t2 * 3. + 1.) * a
            + (t2 * 3. - (t3 + t3)) * b
            + span * mb * (t3 - t2)) as f32
    }
}
