use super::{VoiceCatalog, VoiceCatalogEntry};
use crate::synthesis::{settings::VoiceSelection, voice::VoiceFamily};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VoiceProductKey {
    R2Ai { name: String, vendor: String },
    Bank(String),
}

impl VoiceCatalog {
    pub fn product_revisions(&self, selected: &VoiceSelection) -> Vec<&VoiceCatalogEntry> {
        let Some(entry) = self.entry(selected) else {
            return Vec::new();
        };
        let product = entry.product_key();
        let mut entries: Vec<_> = self.entries
            .iter()
            .filter(|entry| entry.product_key() == product)
            .collect();
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.revision));
        entries
    }
}

impl VoiceCatalogEntry {
    /// Repackaged compatible bundles are revisions of the original R2 product.
    /// Separately named custom builds retain their own identities.
    pub fn product_key(&self) -> VoiceProductKey {
        if self.family == Some(VoiceFamily::Sv2Compatible)
            || self.family == Some(VoiceFamily::Sv1) && !self.database_id.starts_with("flat:")
        {
            VoiceProductKey::R2Ai {
                name: self.display_name.trim().to_lowercase(),
                vendor: self.vendor.trim().to_lowercase(),
            }
        } else {
            VoiceProductKey::Bank(self.database_id.clone())
        }
    }
}
