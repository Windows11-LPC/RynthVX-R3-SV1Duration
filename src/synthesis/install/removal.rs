//! Works out which folders or files to move to the Trash when a voicebank or
//! instrument product, or some of its revisions, is deleted.

use std::path::{Path, PathBuf};

/// What removing revisions of one product has to consider.
pub struct Product {
    /// The product's database ID, which names its folder in the library layout.
    pub id: String,
    /// Each revision's location: its folder, or its model file for banks whose
    /// models sit directly in a shared folder.
    pub revisions: Vec<PathBuf>,
    /// Locations of every other installed revision, of this product or another.
    pub others: Vec<PathBuf>,
    /// Library folders that are scanned and must never be deleted themselves.
    pub roots: Vec<PathBuf>,
}

/// Library folders scanned for voices and instruments, including RynthVX's own.
pub fn library_roots(configured: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = configured.into_iter().collect();
    roots.extend(super::root());
    roots.extend(super::voices_root());
    roots.extend([super::Kind::R3Voice, super::Kind::R2Voice, super::Kind::R2FlatVoice, super::Kind::Instrument]
        .into_iter()
        .filter_map(|kind| super::folder(kind).ok()));
    roots
}

impl Product {
    /// The paths that remove the revisions at `selected` (indices into
    /// `revisions`). Removing every revision takes the product's own folder (named
    /// after its ID) when it holds nothing else, so revisions that failed to scan
    /// go with it.
    pub fn targets(&self, selected: &[usize]) -> Result<Vec<PathBuf>, String> {
        let roots: Vec<PathBuf> = self.roots.iter().filter_map(|root| root.canonicalize().ok()).collect();
        let others: Vec<PathBuf> = self
            .others
            .iter()
            .chain(self.revisions.iter().enumerate().filter(|(index, _)| !selected.contains(index)).map(|(_, path)| path))
            .filter_map(|path| path.canonicalize().ok())
            .collect();
        let inside_root = |path: &Path| {
            roots.iter().any(|root| path != root && path.starts_with(root))
                && !roots.iter().any(|root| root.starts_with(path))
        };
        let holds_others = |path: &Path| others.iter().any(|other| other.starts_with(path));
        let mut targets = Vec::new();
        for &index in selected {
            let source = self.revisions[index].canonicalize().map_err(|error| error.to_string())?;
            let mut target = source.clone();
            if source.is_file()
                && let Some(parent) = source.parent()
                && inside_root(parent)
                && !holds_others(parent)
            {
                target = parent.to_owned();
            }
            if !inside_root(&target) || holds_others(&target) {
                return Err("This location contains other products and cannot be deleted as one revision.".into());
            }
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        if selected.len() == self.revisions.len()
            && let Some(parent) = targets.first().and_then(|target| target.parent())
            && parent.file_name().is_some_and(|name| name.eq_ignore_ascii_case(&self.id))
            && targets.iter().all(|target| target.parent() == Some(parent))
            && inside_root(parent)
            && !holds_others(parent)
        {
            return Ok(vec![parent.to_owned()]);
        }
        Ok(targets)
    }
}
