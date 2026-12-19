use super::super::{VoiceCatalogEntry, VoiceFamily, VoiceRevision};
use std::cmp::Reverse;

pub(super) fn backend_preference(entry: &VoiceCatalogEntry, backend: &str) -> Option<u8> {
    match backend {
        "SVR2AI" => match entry.family {
            Some(VoiceFamily::Sv1) => Some(0),
            Some(VoiceFamily::Sv2Compatible) => Some(1),
            _ => None,
        },
        "SVR3" => entry
            .family
            .filter(|family| family.requires_identity())
            .map(|_| 0),
        _ => Some(0),
    }
}

pub(super) fn choose<'a>(
    entries: impl Iterator<Item = &'a VoiceCatalogEntry>,
    requested: Option<VoiceRevision>,
    backend: &str,
    explicit_id: bool,
    name: &str,
) -> Result<Option<&'a VoiceCatalogEntry>, String> {
    let mut candidates: Vec<_> = entries
        .filter(|entry| explicit_id || backend_preference(entry, backend).is_some())
        .collect();
    if candidates
        .iter()
        .any(|entry| entry.availability.is_loadable())
    {
        candidates.retain(|entry| entry.availability.is_loadable());
    }
    if !explicit_id
        && let Some(preference) = candidates
            .iter()
            .filter_map(|entry| backend_preference(entry, backend))
            .min()
    {
        candidates.retain(|entry| backend_preference(entry, backend) == Some(preference));
    }
    let rank = |entry: &&VoiceCatalogEntry| {
        (
            requested.map_or((0, 0, 0), |revision| entry.revision.distance(revision)),
            Reverse(entry.revision),
            // Flat and native archives can describe the same R2 singer/revision.
            entry.database_id.starts_with("flat:"),
        )
    };
    let Some(best) = candidates.iter().min_by_key(|entry| rank(entry)).copied() else {
        return Ok(None);
    };
    if !explicit_id
        && candidates
            .iter()
            .any(|entry| rank(entry) == rank(&best) && entry.database_id != best.database_id)
    {
        return Err(format!(
            "Multiple voices share the name {name}; select the track's singer again"
        ));
    }
    Ok(Some(best))
}
