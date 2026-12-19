use crate::{app::App, model::EntityId};
use eframe::egui::*;
use std::collections::BTreeSet;
mod field;
mod group;
mod track;
pub use group::{field as group_field, start as start_group};
pub use track::field as track_field;
pub use track::start as start_track;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Track(EntityId),
    Group(EntityId),
}
pub struct Rename {
    target: Target,
    text: String,
    focus: bool,
    shown_frame: Option<u64>,
    surface: Option<Id>,
    tracks: BTreeSet<EntityId>,
}
pub fn show(app: &mut App, ctx: &Context) {
    match app.rename.as_ref().map(|rename| rename.target) {
        Some(Target::Track(_)) => track::end_frame(app, ctx),
        Some(Target::Group(_)) => group::end_frame(app, ctx),
        None => {}
    }
}

fn finish(app: &mut App, rename: Rename) {
    let text = rename.text.trim();
    if text.is_empty() {
        return;
    }
    match rename.target {
        Target::Track(_) => {
            app.editor.rename_tracks(&rename.tracks, text);
        }
        Target::Group(id) => {
            if app
                .editor
                .reference_by_id(id)
                .and_then(|(_, reference)| app.editor.project.group(&reference.group_id))
                .is_some_and(|group| group.name != text)
            {
                app.editor.rename_group(id, text.into());
            }
        }
    }
}
