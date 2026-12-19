use crate::model::Project;
use std::collections::HashSet;

pub(super) fn validate(project: &Project) -> Result<(), String> {
    let mut ids = HashSet::new();
    let mut check = |value: &str, kind: &str| {
        let id =
            uuid::Uuid::parse_str(value).map_err(|_| format!("Project validation failed: invalid {kind} UUID"))?;
        if !ids.insert(id) {
            return Err(format!("Project validation failed: duplicate {kind} UUID"));
        }
        Ok(())
    };
    check(&project.uuid, "Project")?;
    for group in project
        .library
        .iter()
        .chain(project.tracks.iter().map(|track| &track.main_group))
    {
        check(&group.uuid, "Groups")?;

    }
    for track in &project.tracks {
        for reference in track.references() {
            check(&reference.uuid, "Note Group Instance")?;
        }
    }
    Ok(())
}
