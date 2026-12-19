use serde_json::{Value, json};

fn takes(owner: &mut Value) {
    let Some(rows) = owner
        .get_mut("takes")
        .and_then(|set| set.get_mut("takes"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    // External instrument projects store pitch/timbre seeds; the shared editor model also
    // requires a duration seed. Zero leaves instrument performance unchanged.
    for row in rows {
        if let Some(row) = row.as_object_mut() {
            row.entry("seedDuration").or_insert(json!(0));
        }
    }
}

fn group(group: &mut Value) {
    if let Some(notes) = group.get_mut("notes").and_then(Value::as_array_mut) {
        for note in notes {
            if let Some(fields) = note.as_object_mut() {
                fields.entry("lyrics").or_insert(json!(""));
            }
            takes(note);
        }
    }
}

pub(super) fn project(project: &mut Value) {
    if let Some(library) = project.get_mut("library").and_then(Value::as_array_mut) {
        for item in library {
            group(item);
        }
    }
    if let Some(tracks) = project.get_mut("tracks").and_then(Value::as_array_mut) {
        for track in tracks {
            if let Some(main) = track.get_mut("mainGroup") {
                group(main);
            }
            if let Some(main) = track.get_mut("mainRef") {
                takes(main);
            }
            if let Some(references) = track.get_mut("groups").and_then(Value::as_array_mut) {
                for reference in references {
                    takes(reference);
                }
            }
        }
    }
}
