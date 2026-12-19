use crate::model::Extra;

/// Retain instrument performance settings in the project, but keep them out of
/// vocal synthesis and its cache identity when a note track changes source.
pub(super) fn attributes(source: &Extra) -> Extra {
    let mut attributes = super::synthesis_extensions(source);
    for key in [
        "articulations",
        "articulationsFixed",
        "dynamic",
        "fF0VbrMod",
    ] {
        attributes.remove(key);
    }
    attributes
}

pub(super) fn extensions(source: &Extra) -> Extra {
    let mut extensions = super::synthesis_extensions(source);
    extensions.remove("connectsTo");
    extensions.remove("phonemeSource");
    extensions.remove("dynamics");
    extensions
}
