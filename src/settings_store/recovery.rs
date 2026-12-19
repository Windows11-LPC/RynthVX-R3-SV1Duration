use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

pub fn recover_fields<T: Serialize + DeserializeOwned + Default>(
    bytes: &[u8],
) -> Result<T, String> {
    let source: Value = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    if !source.is_object() {
        return Err("Settings must be an object".into());
    }
    let mut recovered = serde_json::to_value(T::default()).map_err(|error| error.to_string())?;
    merge_valid_fields::<T>(&mut recovered, &source, &mut Vec::new());
    serde_json::from_value(recovered).map_err(|error| error.to_string())
}

/// Validate complete field values first, then recover siblings inside a damaged object.
fn merge_valid_fields<T: DeserializeOwned>(
    recovered: &mut Value,
    source: &Value,
    path: &mut Vec<String>,
) {
    let Some(fields) = source.as_object() else {
        return;
    };
    for (name, value) in fields {
        path.push(name.clone());
        let mut candidate = recovered.clone();
        if let Some(target) = field_mut(&mut candidate, path) {
            *target = value.clone();
            if serde_json::from_value::<T>(candidate.clone()).is_ok() {
                *recovered = candidate;
            } else if value.is_object() {
                merge_valid_fields::<T>(recovered, value, path);
            }
        }
        path.pop();
    }
}

fn field_mut<'a>(value: &'a mut Value, path: &[String]) -> Option<&'a mut Value> {
    let mut target = value;
    for (index, name) in path.iter().enumerate() {
        if index + 1 == path.len() {
            target = target
                .as_object_mut()?
                .entry(name.clone())
                .or_insert(Value::Null);
        } else {
            target = target.get_mut(name)?;
        }
    }
    Some(target)
}
