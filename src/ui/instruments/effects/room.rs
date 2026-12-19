mod view;
use crate::model::Project;
use serde_json::{Value, json};
pub(super) use view::show;

pub(crate) fn linked(project: &Project) -> bool {
    project
        .extra
        .get("projectMixer")
        .and_then(|v| v.get("linkRoomSettings"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}
pub(crate) fn apply_link(
    project: &mut Project,
    source: u64,
    before: &Value,
    after: &Value,
    was: bool,
    now: bool,
) {
    if was != now {
        let mixer = project
            .extra
            .entry("projectMixer".into())
            .or_insert_with(|| json!({}));
        mixer["linkRoomSettings"] = json!(now);
    }
    if !now {
        return;
    }
    for key in ["size", "reflectionGain"] {
        if was && before.get(key) == after.get(key) {
            continue;
        }
        let Some(value) = after.get(key) else {
            continue;
        };
        for track in &mut project.tracks {
            if track.id == source || track.is_instrument() || track.is_instrumental() {
                continue;
            }
            let fx = track
                .mixer
                .entry("fxParams".into())
                .or_insert_with(crate::synthesis::effects::Configuration::defaults);
            let Some(fx) = fx.as_object_mut() else {
                continue;
            };
            let room=fx.entry("room").or_insert_with(||json!({"enabled":false,"positionX":0.,"positionY":0.,"size":15.,"reflectionGain":0.}));
            if room.is_object() {
                room[key] = value.clone();
            }
        }
    }
}
