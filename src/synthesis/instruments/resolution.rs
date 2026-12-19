use super::{Catalog, Entry};
use crate::{model::Track, synthesis::voice::VoiceRevision};

impl Catalog {
    pub(super) fn for_track(&self, track: &Track) -> Option<&Entry> {
        let selected = track.instrument.as_ref()?.selection.as_ref();
        if let Some(selected) = selected {
            if let Some(entry) = self
                .entries
                .iter()
                .find(|entry| entry.selection == *selected)
            {
                return Some(entry);
            }
            let revisions: Vec<_> = self
                .entries
                .iter()
                .filter(|entry| entry.selection.database_id == selected.database_id)
                .collect();
            if !revisions.is_empty() {
                return closest_revision(&revisions, Some(selected.revision));
            }
        }

        let database = &track.main_ref.database;
        let database_id = database.get("id").and_then(serde_json::Value::as_str);
        if selected.is_some_and(|selected| database_id.is_some_and(|id| id != selected.database_id))
        {
            return None;
        }
        let name = database
            .get("name")?
            .as_str()
            .filter(|name| !name.is_empty())?;
        let vendor = database
            .get("vendor")
            .and_then(serde_json::Value::as_str)
            .filter(|vendor| !vendor.is_empty());
        let candidates: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| {
                entry.name == name && vendor.is_none_or(|vendor| entry.vendor == vendor)
            })
            .collect();
        let first = *candidates.first()?;
        // An older IXP can name an expansion whose UUID changed between releases.
        // Only resolve a unique installed expansion; names alone cannot disambiguate vendors.
        if candidates
            .iter()
            .any(|entry| entry.selection.database_id != first.selection.database_id)
        {
            return None;
        }
        let requested = selected
            .map(|selected| selected.revision)
            .or_else(|| database.get("version")?.as_str()?.parse().ok());
        closest_revision(&candidates, requested)
    }
}

fn closest_revision<'a>(
    entries: &[&'a Entry],
    requested: Option<VoiceRevision>,
) -> Option<&'a Entry> {
    entries.iter().copied().min_by_key(|entry| {
        (
            requested.map(|revision| revision.distance(entry.selection.revision)),
            std::cmp::Reverse(entry.selection.revision),
            entry.auxiliary.is_none(),
        )
    })
}
