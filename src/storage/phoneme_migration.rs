use crate::{
    model::*,
    synthesis::{
        phone_conversion::PhoneConversion,
        settings::SynthesisSettings,
        voice::{VoiceCatalog, VoiceFamily},
    },
};
use std::collections::HashMap;

pub(super) fn mark(project: &mut Project) {
    for dictionary in project.dictionaries.values_mut() {
        dictionary
            .legacy_entries
            .extend(dictionary.entries.keys().cloned());
    }
    for group in project
        .library
        .iter_mut()
        .chain(project.tracks.iter_mut().map(|track| &mut track.main_group))
    {
        for note in &mut group.notes {
            if !note.phonemes.is_empty()
                && note
                    .attributes
                    .get("phoneset")
                    .and_then(serde_json::Value::as_str)
                    != Some("system")
            {
                note.extra
                    .insert("rynthvLegacyPhonemes".into(), note.phonemes.clone().into());
            }
        }
    }
}

/// Resolve legacy alphabets before writing a modern native SVP. RVP retains
/// deferred provenance, so a missing bank never loses its original symbols.
pub(super) fn for_export(project: &mut Project) -> Result<(), String> {
    if project
        .dictionaries
        .values()
        .any(|dictionary| !dictionary.legacy_entries.is_empty())
    {
        let settings = SynthesisSettings::load()?;
        let directory = settings
            .phoneme_data
            .r3_ai_2
            .as_deref()
            .unwrap_or(std::path::Path::new(""));
        let converter = PhoneConversion::discover(directory, settings.phone_conversion.as_deref())
            .map_err(|error| error.to_string())?;
        for dictionary in project.dictionaries.values_mut() {
            for word in &dictionary.legacy_entries {
                if let Some(phones) = dictionary.entries.get_mut(word) {
                    let tokens = phones
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                    *phones = converter
                        .direction(0, dictionary.language.id(), &tokens)
                        .map_err(|error| error.to_string())?
                        .join(" ");
                    dictionary.xsampa_entries.remove(word);
                }
            }
            dictionary.legacy_entries.clear();
        }
    }
    if !project
        .library
        .iter()
        .chain(project.tracks.iter().map(|track| &track.main_group))
        .flat_map(|group| &group.notes)
        .any(Note::has_legacy_phonemes)
    {
        return Ok(());
    }
    let pending = project
        .library
        .iter()
        .chain(project.tracks.iter().map(|track| &track.main_group))
        .filter(|group| group.notes.iter().any(Note::has_legacy_phonemes))
        .map(|group| group.uuid.clone())
        .collect::<std::collections::HashSet<_>>();
    let settings = SynthesisSettings::load()?;
    let mut catalog = VoiceCatalog::default();
    for (_, root) in settings.scan_roots() {
        if let Ok(found) = VoiceCatalog::scan(&root) {
            catalog.entries.extend(found.entries);
        }
    }
    let mut contexts = HashMap::<String, Vec<(Language, bool)>>::new();
    for track in &project.tracks {
        for reference in track.references() {
            if !pending.contains(&reference.group_id) {
                continue;
            }
            let Some(selection) = catalog.resolve(&track.main_ref.database, &reference.database)?
            else {
                continue;
            };
            let Some(configuration) = catalog
                .entries
                .iter()
                .find(|entry| {
                    entry.database_id == selection.database_id
                        && entry.revision == selection.revision
                })
                .and_then(|entry| entry.configuration.as_ref())
            else {
                continue;
            };
            let native =
                Language::parse(&configuration.default_language).ok_or("Unknown voice language")?;
            let language = database_language(
                &reference.database,
                database_language(&track.main_ref.database, native)?,
            )?;
            contexts
                .entry(reference.group_id.clone())
                .or_default()
                .push((
                    language,
                    matches!(
                        configuration.family,
                        VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible
                    ),
                ));
        }
    }
    let directory = settings
        .phoneme_data
        .r3_ai_2
        .as_deref()
        .unwrap_or(std::path::Path::new(""));
    let mut conversion = None;
    for group in project
        .library
        .iter_mut()
        .chain(project.tracks.iter_mut().map(|track| &mut track.main_group))
    {
        for note in &mut group.notes {
            if !note.has_legacy_phonemes() {
                continue;
            }
            let override_language = note
                .attributes
                .get("languageOverride")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .and_then(Language::parse);
            // Without one installed voice context the target alphabet is unknown, so
            // the note keeps its original legacy phonemes and provenance unchanged.
            let Some(entries) = contexts.get(&group.uuid) else {
                continue;
            };
            let mut versions = entries
                .iter()
                .map(|(language, modern)| (override_language.unwrap_or(*language), *modern));
            let Some(first) = versions.next() else {
                continue;
            };
            if versions.any(|value| value != first) {
                continue;
            }
            if first.1 {
                if conversion.is_none() {
                    conversion = Some(
                        PhoneConversion::discover(directory, settings.phone_conversion.as_deref())
                            .map_err(|error| error.to_string())?,
                    );
                }
                let tokens = note
                    .phonemes
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                let upgraded = conversion
                    .as_ref()
                    .expect("conversion was loaded")
                    .direction(0, first.0.id(), &tokens)
                    .map_err(|error| error.to_string())?;
                if upgraded.len() != tokens.len() {
                    return Err("Legacy phoneme migration changed control ownership".into());
                }
                note.phonemes = upgraded.join(" ");
                note.attributes.insert("phoneset".into(), "system".into());
            }
            note.extra.remove("rynthvLegacyPhonemes");
        }
    }
    Ok(())
}
