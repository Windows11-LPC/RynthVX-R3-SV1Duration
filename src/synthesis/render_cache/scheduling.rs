use super::{OwnerId, RenderCache, RenderJob, State};
use std::sync::{Arc, atomic::AtomicBool};

impl RenderCache {
    pub fn reuse_queued(&mut self) {
        // Plan edits and retries invalidate this marker; ordinary cursor advances
        // cannot introduce a newly reusable completed render.
        if self.reused_revision == Some(self.publication_revision) {
            return;
        }
        let queued: Vec<_> = self
            .owners
            .iter()
            .filter(|(_, owner)| matches!(owner.state, State::Queued))
            .map(|(&id, _)| id)
            .collect();
        for id in queued {
            if let Some(rendered) = self.reusable(id) {
                self.owners
                    .get_mut(&id)
                    .expect("queued owner")
                    .complete(rendered);
                self.advance_publication();
            }
        }
        self.reused_revision = Some(self.publication_revision);
    }

    pub fn queued_owners(&self) -> Vec<OwnerId> {
        self.owners
            .iter()
            .filter(|(id, owner)| {
                matches!(owner.state, State::Queued)
                    && !self.equivalent.get(**id).iter().any(|other| {
                        self.owners
                            .get(other)
                            .is_some_and(|owner| matches!(owner.state, State::Running(_)))
                    })
            })
            .map(|(&id, _)| id)
            .collect()
    }

    pub fn take_owner(&mut self, id: OwnerId) -> Option<RenderJob> {
        let owner = self.owners.get(&id)?;
        if !matches!(owner.state, State::Queued)
            || self.equivalent.get(id).iter().any(|other| {
                self.owners
                    .get(other)
                    .is_some_and(|owner| matches!(owner.state, State::Running(_)))
            })
        {
            return None;
        }
        self.next_serial = self
            .next_serial
            .checked_add(1)
            .expect("render serial exhausted");
        let owner = self.owners.get_mut(&id)?;
        let job = RenderJob {
            request: Arc::clone(&owner.request),
            base: owner.committed.clone(),
            generation: self.generation,
            serial: self.next_serial,
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        owner.state = State::Running(job.clone());
        Some(job)
    }

    pub fn take_next(&mut self) -> Option<RenderJob> {
        self.reuse_queued();
        let id = self
            .queued_owners()
            .into_iter()
            .min_by_key(|id| (self.owners[id].request.coverage.sample_start.0, *id))?;
        self.take_owner(id)
    }
}
