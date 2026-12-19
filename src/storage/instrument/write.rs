use crate::model::Project;
use serde_json::{Value, json};

fn takes(owner: &mut Value) {
    if let Some(rows) = owner
        .get_mut("takes")
        .and_then(|set| set.get_mut("takes"))
        .and_then(Value::as_array_mut)
    {
        for take in rows {
            if let Some(fields) = take.as_object_mut() {
                fields.remove("seedDuration");
            }
        }
    }
}

fn reference(reference: &mut Value) {
    takes(reference);
    if let Some(fields) = reference.as_object_mut() {
        fields.remove("rynthvAlternateDatabase");
    }
}

fn group(group: &mut Value) {
    if let Some(fields) = group.as_object_mut() {
        fields.remove("vocalModes");
    }
    if let Some(notes) = group.get_mut("notes").and_then(Value::as_array_mut) {
        for note in notes {
            takes(note);
            if let Some(fields) = note.as_object_mut() {
                for key in ["lyrics", "phonemes", "musicalType"] {
                    fields.remove(key);
                }
            }
        }
    }
}

pub(crate) fn encode(project: &Project) -> Result<Vec<u8>, String> {
    let mut value = serde_json::to_value(project).map_err(|error| error.to_string())?;
    value["version"] = json!(super::VERSION);
    value.as_object_mut().unwrap().remove("rynthvDictionaries");
    if let Some(library) = value.get_mut("library").and_then(Value::as_array_mut) {
        for item in library {
            group(item);
        }
    }
    let tracks = value["tracks"].as_array_mut().unwrap();
    for (track, source) in tracks.iter_mut().zip(&project.tracks) {
        let fields = track.as_object_mut().unwrap();
        fields.remove("rynthvInstrument");
        fields.remove("rynthvAlternateTrackSource");
        if let Some(instrument) = &source.instrument {
            let database = &mut track["mainRef"]["database"];
            if !database.is_object() {
                *database = json!({});
            }
            database["backendType"] = json!("W");
            if let Some(selection) = &instrument.selection {
                if database
                    .get("name")
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
                {
                    return Err(format!(
                        "Instrument X export: instrument name is missing for track {}",
                        source.name
                    ));
                }
                database["id"] = json!(selection.database_id);
                database["version"] = json!(selection.revision);
            }
        }
        group(&mut track["mainGroup"]);
        reference(&mut track["mainRef"]);
        if let Some(references) = track.get_mut("groups").and_then(Value::as_array_mut) {
            for item in references {
                reference(item);
            }
        }
    }
    serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())
}
