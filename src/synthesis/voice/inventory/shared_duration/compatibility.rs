use crate::synthesis::{
    stages::{
        compatible_duration::{CompatibleDurationStage, ROOT_TYPE_ID},
        duration::DurationStage,
    },
    voice::{
        DURATION_ROOT_TYPE_ID, PHONETIC_MAP_TYPE_ID, PhoneSet, PreparedModule, PreparedTree,
        PreparedVoice, Result, TensorStorage, VoiceFamily,
    },
};

fn tables(tree: &PreparedTree) -> Vec<&PhoneSet> {
    tree.nodes()
        .iter()
        .filter_map(|node| match &node.module {
            PreparedModule::PhoneSet(table) => Some(table),
            _ => None,
        })
        .collect()
}

fn descriptors(tree: &PreparedTree) -> Result<Vec<Vec<u8>>> {
    tree.nodes()
        .iter()
        .enumerate()
        .filter(|(_, node)| node.type_id == PHONETIC_MAP_TYPE_ID)
        .map(|(index, _)| tree.resource_bytes(index).map(|bytes| bytes.into_owned()))
        .collect()
}

fn covers_legacy_phone_tables(pitch: &PreparedTree, duration: &PreparedTree) -> bool {
    let required = tables(pitch);
    let available = tables(duration);
    // Legacy stages resolve language and phone names in their own tables.
    // Newer shared models can add languages and phones while retaining the
    // complete vocabulary used by an older bank.
    !required.is_empty()
        && required.iter().all(|source| {
            available
                .iter()
                .find(|target| target.name == source.name)
                .is_some_and(|target| {
                    source.symbols.iter().all(|symbol| {
                        source
                            .lookup(symbol)
                            .zip(target.lookup(symbol))
                            .is_some_and(|(left, right)| {
                                left.class == right.class
                                    && left.mapped_symbol == right.mapped_symbol
                            })
                    })
                })
        })
}

pub(super) fn matches(voice: &PreparedVoice, duration: &PreparedTree) -> Result<bool> {
    let root = duration.node(duration.root_index())?;
    let pitch = voice.model("f0")?;
    match voice.family {
        VoiceFamily::Sv2 => {
            if root.type_id != DURATION_ROOT_TYPE_ID || root.children.len() != 14 {
                return Ok(false);
            }
            let conditioning = duration.tensor(root.children[1])?;
            match (conditioning, voice.speakers.len()) {
                (TensorStorage::FloatVector { .. }, 0) => {}
                (TensorStorage::FloatMatrix { rows: 1, .. }, 0) => {}
                (TensorStorage::FloatMatrix { rows, .. }, count) if count > 0 && *rows == count => {
                }
                _ => return Ok(false),
            }
            let speaker = (!voice.speakers.is_empty()).then_some(0);
            if DurationStage::prepare(duration, 0, speaker).is_err() {
                return Ok(false);
            }
        }
        VoiceFamily::Sv2Compatible => {
            if root.type_id != ROOT_TYPE_ID || CompatibleDurationStage::validate(duration).is_err()
            {
                return Ok(false);
            }
            return Ok(covers_legacy_phone_tables(pitch, duration));
        }
        _ => return Ok(false),
    }
    let left = tables(pitch);
    let right = tables(duration);
    if left.len() != right.len()
        || !left.iter().zip(right).all(|(a, b)| {
            a.name == b.name
                && a.symbols == b.symbols
                && a.classes_by_symbol == b.classes_by_symbol
                && a.mapped_symbols == b.mapped_symbols
                && a.classes == b.classes
        })
    {
        return Ok(false);
    }
    let pitch_descriptors = descriptors(pitch)?;
    let duration_descriptors = descriptors(duration)?;
    Ok((!left.is_empty() || !pitch_descriptors.is_empty())
        && pitch_descriptors == duration_descriptors)
}
