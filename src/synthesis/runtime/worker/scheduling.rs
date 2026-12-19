mod priority;

use super::state::WorkState;
use crate::synthesis::plan::OwnerId;

impl WorkState<'_, '_> {

    pub fn next_work(&self) -> Option<(OwnerId, f64)> {
        self.next_work_with_preparation(self.preparation_limit == 0 || self.preparing.len() < self.preparation_limit)
    }

    pub fn next_work_with_preparation(&self, allow_preparation: bool) -> Option<(OwnerId, f64)> {
        let mut owners = if allow_preparation { self.cache.queued_owners() } else { Vec::new() };
        if self.pitch_preview {
            owners.retain(|owner| self.plan.changes.iter()
                .any(|change| change.owner == *owner && change.new.is_some()));
        }
        // Interactive pitch preview needs predicted pitch, not timbre or PCM.
        // Prepared sessions remain available when the gesture is committed.
        if !self.pitch_preview {
            owners.extend(self.sessions.keys().copied());
        }
        let lookahead = if self.playing { 4 } else { 1 };
        let upcoming = self.next_upcoming_target(&owners);
        let mut targets: Vec<_> = (0..lookahead)
            .map(|offset| self.demand_seconds + f64::from(offset) * 0.5)
            .chain(upcoming)
            .collect();
        targets.sort_by(f64::total_cmp);
        targets.dedup();
        for seconds in targets {
            for &owner in &owners {
                if let Some(target) = self.needed_at(owner, seconds) {
                    return Some((owner, target));
                }
            }
            if self.preparation_pending_at(seconds) {
                // Protect both the playhead and the nearest upcoming PCM when
                // the playhead is in silence. Distant preparation must wait.
                return None;
            }
        }

        owners.into_iter().map(|owner| {
                let audible = self.next_audible_target(owner);
                let seconds=audible.unwrap_or_else(||self.plan.requests.get(&owner)
                    .map_or(self.demand_seconds,|r|r.coverage.sample_start.0 as f64/f64::from(r.coverage.sample_rate)));

                (owner, seconds, audible.is_none())
            })
            .min_by(|(a, ta, silent_a), (b, tb, silent_b)| {
                silent_a.cmp(silent_b)
                    .then_with(||(ta < &self.demand_seconds).cmp(&(tb < &self.demand_seconds)))
                    .then_with(|| ta.total_cmp(tb))
                    .then_with(|| (!self.sessions.contains_key(a)).cmp(&!self.sessions.contains_key(b)))
                    .then_with(|| a.cmp(b))
            })
            .map(|(owner,seconds,_)|(owner,seconds))
    }

    fn preparation_pending_at(&self, seconds: f64) -> bool {
        self.preparing.iter().any(|&owner| self.needed_at(owner, seconds).is_some())
    }
}

#[cfg(feature="acoustic-diagnostic")]
pub fn diagnostic(project:&crate::model::Project,seconds:f64)->serde_json::Value {
    use super::Command;
    use crate::synthesis::{plan::Planner,runtime::mixer::LiveMixer};
    let mut planner=Planner::default();
    let plan=planner.update(project,0,|_|Some("queue-observation".into())).clone();
    let mut state=WorkState::new();
    state.apply(Command::Plan{plan:plan.clone(),revision:0,solo_tracks:Default::default(),pitch_preview:false});
    state.live=Some(LiveMixer::new(&plan,&Default::default()).expect("valid project mixer"));
    state.demand_seconds=seconds;state.playing=true;
    let rows=state.cache.queued_owners().into_iter().map(|owner| {
        serde_json::json!({"owner":owner,"coverage_start":plan.requests[&owner].coverage.sample_start.0 as f64/48000.0,
            "next_needed":state.live.as_ref().and_then(|l|l.next_needed(owner,seconds))})
    }).collect::<Vec<_>>();
    let previous=plan.requests.iter().min_by_key(|(owner,r)|(r.coverage.sample_start.0,**owner)).map(|(&owner,_)|owner);
    serde_json::json!({"demand_seconds":seconds,"queued":rows,"previous_background_owner_without_warm_cursor":previous,
        "actual_next_work":state.next_work(),"neural_execution":false})
}
