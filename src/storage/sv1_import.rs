use crate::model::Project;
use serde_json::Value;

/// Resolve the old project's implicit note mode before its container version
/// is replaced. This preserves legacy playback when saving and reopening as RVP.
pub(super) fn prepare(project: &mut Project) {
    if !(113..=super::SV1_VERSION_MAX).contains(&project.version) {
        return;
    }
    let instant = project.version >= 120
        && project
            .extra
            .get("instantModeEnabled")
            .and_then(Value::as_bool)
            != Some(false);
    for group in project
        .library
        .iter_mut()
        .chain(project.tracks.iter_mut().map(|track| &mut track.main_group))
    {
        for note in &mut group.notes {
            note.extra
                .entry("instantMode".into())
                .or_insert_with(|| Value::Bool(instant || note.lyrics == "br"));
        }
    }
}
