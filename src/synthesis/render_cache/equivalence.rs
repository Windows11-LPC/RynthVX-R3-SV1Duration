use super::{OwnerId, RenderCache, RenderPlan, RenderedClip};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Default)]
pub(super) struct EquivalentOwners {
    owners: BTreeMap<OwnerId, Arc<[OwnerId]>>,
}

impl EquivalentOwners {
    pub(super) fn new(plan: &RenderPlan) -> Self {
        // Inputs are immutable for a plan. Compare them once here instead of
        // rescanning every note and parameter on each scheduling/publication tick.
        // UUID only narrows candidates; the full input must still match.
        let mut by_group = BTreeMap::<&str, Vec<Vec<OwnerId>>>::new();
        for (&id, request) in &plan.requests {
            let groups = by_group.entry(&request.input.group_id).or_default();
            if let Some(group) = groups
                .iter_mut()
                .find(|group| *plan.requests[&group[0]].input == *request.input)
            {
                group.push(id);
            } else {
                groups.push(vec![id]);
            }
        }
        let mut owners = BTreeMap::new();
        for group in by_group.into_values().flatten() {
            // Preserve plan order for reuse selection and mirrored publication.
            let group: Arc<[OwnerId]> = group.into();
            for &id in group.iter() {
                owners.insert(id, Arc::clone(&group));
            }
        }
        Self { owners }
    }

    pub(super) fn get(&self, owner: OwnerId) -> &[OwnerId] {
        self.owners
            .get(&owner)
            .map_or(&[], |owners| owners.as_ref())
    }
}

impl RenderCache {
    pub(crate) fn equivalent_owners(&self, owner: OwnerId) -> &[OwnerId] {
        self.equivalent.get(owner)
    }

    pub(super) fn reusable(&self, id: OwnerId) -> Option<Arc<RenderedClip>> {
        let input = &self.owners.get(&id)?.request.input;
        self.equivalent.get(id).iter().find_map(|id| {
            let completed = self.owners.get(id)?.ready()?;
            (*completed.input == **input).then(|| Arc::clone(&completed.clip))
        })
    }
}
