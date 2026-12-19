use super::WorkState;
use crate::synthesis::{plan::OwnerId, runtime::mixer};

impl WorkState<'_, '_> {
    fn is_audible(&self, owner: OwnerId) -> bool {
        self.plan.output_controls.get(&owner).is_some_and(|output| {
            !output.reference_muted
                && output
                    .mixer
                    .get("mute")
                    .and_then(serde_json::Value::as_bool)
                    != Some(true)
                && (self.solo_tracks.is_empty() || self.solo_tracks.contains(&output.track_id))
        })
    }

    fn separate_processing(&self, owner: OwnerId) -> bool {
        self.plan
            .output_controls
            .get(&owner)
            .is_some_and(|output| output.rocoflex || mixer::has_effects(&output.mixer))
    }

    fn pending_target(&self, owner: OwnerId) -> Option<f64> {
        let coverage = self.plan.requests.get(&owner)?.coverage;
        if coverage.sample_rate == 0 || coverage.sample_start.0 >= coverage.sample_end.0 {
            return None;
        }
        let rate = f64::from(coverage.sample_rate);
        let begin = coverage.sample_start.0 as f64 / rate;
        let end = coverage.sample_end.0 as f64 / rate;
        Some(if self.demand_seconds < end {
            begin.max(self.demand_seconds)
        } else {
            begin
        })
    }

    pub(super) fn next_audible_target(&self, owner: OwnerId) -> Option<f64> {
        self.cache
            .equivalent_owners(owner)
            .iter()
            .filter_map(|&mirror| {
                if !self.is_audible(mirror) {
                    return None;
                }
                if self.separate_processing(mirror) {
                    // Effects and Rocoflex consume source PCM outside LiveMixer.
                    // They have the same foreground priority as dry voice tracks.
                    match self.sessions.get(&owner) {
                        Some(session) => session.prepared.next_needed(self.demand_seconds),
                        None => self.pending_target(mirror),
                    }
                } else {
                    self.live
                        .as_ref()
                        .and_then(|live| live.next_needed(mirror, self.demand_seconds))
                }
            })
            .min_by(f64::total_cmp)
    }

    pub(super) fn needed_at(&self, owner: OwnerId, seconds: f64) -> Option<f64> {
        self.cache
            .equivalent_owners(owner)
            .iter()
            .find_map(|&mirror| {
                if !self.is_audible(mirror) {
                    return None;
                }
                if self.separate_processing(mirror) {
                    let coverage = self.plan.requests.get(&mirror)?.coverage;
                    let sample = seconds * f64::from(coverage.sample_rate);
                    if sample < coverage.sample_start.0 as f64
                        || sample >= coverage.sample_end.0 as f64
                    {
                        return None;
                    }
                    self.sessions
                        .get(&owner)
                        .is_none_or(|session| session.prepared.needs_audio(seconds))
                        .then_some(seconds)
                } else {
                    let live = self.live.as_ref()?;
                    live.needs(mirror, seconds)
                        .then(|| live.next_needed(mirror, seconds))
                        .flatten()
                }
            })
    }

    pub(super) fn next_upcoming_target(&self, owners: &[OwnerId]) -> Option<f64> {
        owners
            .iter()
            .chain(&self.preparing)
            .filter_map(|&owner| self.next_audible_target(owner))
            .filter(|&seconds| seconds >= self.demand_seconds)
            .min_by(f64::total_cmp)
    }
}
