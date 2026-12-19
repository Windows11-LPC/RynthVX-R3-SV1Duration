use super::ProjectFormat;
use crate::model::{Project, Track};
use std::collections::HashSet;

pub(super) fn includes_track(format: ProjectFormat, track: &Track) -> bool {
    match format {
        ProjectFormat::Svp => !track.is_instrument() && track.rocoflex.is_none(),
        ProjectFormat::Ixp => track.is_instrument() || track.is_instrumental(),
        _ => true,
    }
}

pub(super) fn prepare(project: &mut Project, format: ProjectFormat) {
    if !matches!(format, ProjectFormat::Svp | ProjectFormat::Ixp) {
        return;
    }
    let referenced: HashSet<_> = project.tracks.iter()
        .filter(|track| includes_track(format, track))
        .flat_map(Track::references)
        .map(|reference| reference.group_id.clone())
        .collect();
    for track in &project.tracks {
        if !includes_track(format, track) && referenced.contains(&track.main_group.uuid) {
            project.library.push(track.main_group.clone());
        }
    }
    project.tracks.retain(|track| includes_track(format, track));
    project.library.retain(|group| referenced.contains(&group.uuid));
    for (index, track) in project.tracks.iter_mut().enumerate() {
        track.disp_order = index as i32;
        track.alternate_track_source = None;
        if format == ProjectFormat::Ixp {
            track.lyric_source = None;
        }
        track.main_ref.alternate_database = None;
        for reference in &mut track.groups {
            reference.alternate_database = None;
        }
    }
    if project.tracks.is_empty() {
        let mut track = Track::new(0);
        if format == ProjectFormat::Ixp {
            track.instrument = Some(Default::default());
        }
        project.tracks.push(track);
    }
    if format == ProjectFormat::Ixp {
        project.dictionaries.clear();
    }
}
