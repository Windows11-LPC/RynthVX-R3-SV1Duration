use crate::{app::App, synthesis::instruments::Entry};
use eframe::egui::Context;
use std::path::{Path, PathBuf};

/// Offer every installed revision of `entry`'s instrument for deletion. A revision
/// is its folder of models, `<instrument id>/<revision>/`.
pub(super) fn request(app: &App, ctx: &Context, entry: &Entry) {
    let catalog = &app.synthesis.instruments.catalog;
    let folder = |entry: &Entry| entry.main.parent().map_or_else(|| entry.main.clone(), Path::to_path_buf);
    let mut versions: Vec<&Entry> = Vec::new();
    for candidate in catalog.entries.iter().filter(|candidate| candidate.selection.database_id == entry.selection.database_id) {
        if !versions.iter().any(|version| version.selection == candidate.selection) {
            versions.push(candidate);
        }
    }
    versions.sort_by_key(|version| std::cmp::Reverse(version.selection.revision));
    let others: Vec<PathBuf> = catalog
        .entries
        .iter()
        .filter(|other| other.selection.database_id != entry.selection.database_id)
        .map(folder)
        .collect();
    let labels = versions.iter().map(|version| crate::lformat!("Version {}", version.selection.revision)).collect();
    let current = versions.iter().position(|version| version.selection == entry.selection).unwrap_or(0);
    let product = crate::synthesis::install::Product {
        id: entry.selection.database_id.clone(),
        revisions: versions.iter().map(|version| folder(version)).collect(),
        others,
        roots: crate::ui::product_removal::roots(app),
    };
    let name = crate::i18n::t(&entry.name);
    crate::ui::product_removal::request(ctx, crate::ui::product_removal::Kind::Instrument, name, labels, current, product);
}
