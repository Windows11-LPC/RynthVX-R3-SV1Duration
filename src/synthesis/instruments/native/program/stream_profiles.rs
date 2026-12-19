use std::sync::Arc;

/// A command-18 allocation profile. Entries correspond to graph node indices.
#[derive(Clone)]
pub(crate) struct StreamProfile {
    pub frames: usize,
    pub nodes: Arc<[[u32; 4]]>,
}

/// Selects the nearest profile above the request, clamping requests outside
/// the available range. Its alternate mode prefers the floor.
pub(crate) fn select(
    profiles: &[StreamProfile],
    requested_frames: usize,
    prefer_floor: bool,
) -> Option<&StreamProfile> {
    let mut floor: Option<&StreamProfile> = None;
    let mut ceiling: Option<&StreamProfile> = None;
    for profile in profiles {
        if profile.frames <= requested_frames {
            if floor.is_none_or(|current| current.frames < profile.frames) {
                floor = Some(profile);
            }
        } else if ceiling.is_none_or(|current| profile.frames < current.frames) {
            ceiling = Some(profile);
        }
    }
    match (floor, ceiling) {
        (Some(profile), _) if prefer_floor || profile.frames == requested_frames => Some(profile),
        (_, Some(profile)) => Some(profile),
        (profile, None) => profile,
    }
}
