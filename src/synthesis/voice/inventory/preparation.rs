use super::{LoadedModel, LoadedTree, VoiceFile};
use crate::synthesis::voice::{
    PreparedTree, Result, VoiceConfiguration, VoiceFamily,
    preparation::{PreparedFile, PreparedModel},
};
use std::sync::Arc;

pub(super) fn file(
    model: &LoadedModel,
    metadata: &VoiceFile,
    configuration: &VoiceConfiguration,
) -> Result<PreparedFile> {
    let mut prepared = Vec::new();
    for (index, graph) in metadata.graphs.iter().enumerate() {
        let native = configuration.family == VoiceFamily::Sv1
            && matches!(graph.role, "f0" | "timbre" | "vocoder");
        let legacy = native
            || configuration.family == VoiceFamily::Sv2Compatible
                && matches!(graph.role, "duration" | "f0" | "timbre");
        let tree = match model {
            LoadedModel::Dnni { archive, trees } => match &trees[index] {
                LoadedTree::Indexed(graph) => {
                    PreparedTree::prepare_execution(Arc::clone(archive), graph, legacy)
                }
                LoadedTree::Embedded { resource_index } => archive
                    .read(*resource_index, None)
                    .and_then(|bytes| PreparedTree::prepare_embedded_execution(&bytes, legacy)),
            },
            LoadedModel::Nofs { trees } => {
                PreparedTree::prepare_embedded_execution(&trees[index], native)
            }
        };
        match tree {
            Ok(tree) => prepared.push(PreparedModel {
                role: graph.role,
                tree: Arc::new(tree),
            }),
            Err(_)
                if graph.role == "duration"
                    && matches!(
                        configuration.family,
                        VoiceFamily::Sv2 | VoiceFamily::Sv2Compatible
                    ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(PreparedFile {
        name: metadata.name.clone(),
        trees: prepared,
    })
}
