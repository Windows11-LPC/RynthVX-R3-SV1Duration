use super::{InstrumentTrack, RocoflexTrack, Track};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct TrackSource {
    instrument: Option<InstrumentTrack>,
    rocoflex: Option<RocoflexTrack>,
}

impl Track {
    pub fn switch_note_track_type(&mut self) -> Result<(), String> {
        if self.is_instrumental() {
            return Err("Audio tracks cannot be switched to voice or instrument tracks".into());
        }
        let was_instrument = self.is_instrument();
        let next = self
            .alternate_track_source
            .clone()
            .unwrap_or_else(|| TrackSource {
                instrument: (!was_instrument).then(InstrumentTrack::default),
                rocoflex: None,
            });
        if next.instrument.is_some() == was_instrument {
            return Err("Saved alternate track source has the wrong track type".into());
        }
        for reference in self.references() {
            if !reference.database.is_object()
                || reference
                    .alternate_database
                    .as_ref()
                    .is_some_and(|value| !value.is_object())
            {
                return Err("Track source database must be an object".into());
            }
        }

        let previous = TrackSource {
            instrument: self.instrument.clone(),
            rocoflex: self.rocoflex.clone(),
        };
        self.instrument = next.instrument;
        self.rocoflex = next.rocoflex;
        self.alternate_track_source = Some(previous);
        for reference in std::iter::once(&mut self.main_ref).chain(&mut self.groups) {
            let database = reference
                .alternate_database
                .take()
                .unwrap_or_else(|| json!({}));
            let previous = std::mem::replace(&mut reference.database, database);
            reference.alternate_database = Some(previous);
        }
        Ok(())
    }
}
