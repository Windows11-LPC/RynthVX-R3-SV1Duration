//! Shared JSON clipboard format and its system-clipboard summary marker.
mod content;
mod transport;
#[cfg(windows)]
mod windows;
pub use content::Content;
use serde::{Deserialize, Serialize};
pub const PREFIX: &str = "SVR2CLIP\n";
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Summary {
    pub notes: usize,
    pub groups: usize,
    pub has_parameters: bool,
    pub pitch_controls: usize,
}

pub fn can_paste() -> bool {
    #[cfg(windows)]
    {
        windows::summary().is_some_and(|s| {
            s.notes > 0 || s.groups > 0 || s.has_parameters || s.pitch_controls > 0
        })
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn can_paste_notes() -> bool {
    #[cfg(windows)]
    {
        windows::summary().is_some_and(|s| s.notes > 0)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn can_paste_groups() -> bool {
    #[cfg(windows)]
    {
        windows::summary().is_some_and(|s| s.groups > 0)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn read(text: &str) -> Result<Content, String> {
    let header = text
        .strip_prefix(PREFIX)
        .or_else(|| text.strip_prefix("SVR2CLIP\r\n"))
        .ok_or("Invalid clipboard data.")?;
    let summary: Summary = serde_json::from_str(header).map_err(|_| "Invalid clipboard data.")?;
    let content = Content::decode(&transport::read()?)?;
    if content.summary() != summary {
        return Err("Clipboard data has changed.".into());
    }
    Ok(content)
}

pub fn write(content: &Content) -> Result<String, String> {
    content.validate()?;
    let bytes = serde_json::to_vec_pretty(content).map_err(|_| "Invalid clipboard data.")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Clipboard data is too large.".into());
    }
    transport::write(&bytes)?;
    Ok(format!(
        "{PREFIX}{}",
        serde_json::to_string(&content.summary()).map_err(|_| "Invalid clipboard data.")?
    ))
}
