use super::Editor;
use crate::{
    model::{EntityId, Extra},
    synthesis::sv1_defaults::{Sv1Default, VIBRATO_MODULATION},
};
use serde_json::{Map, Value};

impl Editor {
    /// Resolves an R2 note default as R2 does: the selected group's voice,
    /// then its track's voice, then R2's initial value.
    pub fn sv1_voice_default(&self, control: Sv1Default) -> Result<(EntityId, f64), String> {
        let track = self.current_track();
        if track.is_instrumental() {
            return Err("Instrumental tracks have no voice defaults".into());
        }
        let reference = self.active_ref().unwrap_or(&track.main_ref);
        let read = |extra: &Extra| {
            extra.get("voice").and_then(|voice| voice.get(control.key)).filter(|value| !value.is_null()).cloned()
        };
        let value = match read(&reference.extra).or_else(|| read(&track.main_ref.extra)) {
            None => control.initial,
            Some(value) => value
                .as_f64()
                .filter(|value| value.is_finite())
                .ok_or_else(|| format!("Invalid {} default", control.label))?,
        };
        Ok((reference.id, value))
    }

    pub fn set_sv1_voice_default(&mut self, reference_id: EntityId, control: Sv1Default, value: f64) -> Result<bool, String> {
        if self.is_editing() {
            return Err("Finish the current edit first".into());
        }
        if !control.contains(value) {
            return Err(format!("{} must be between {} and {}", control.label, control.min, control.max));
        }
        let (selected, previous) = self.sv1_voice_default(control)?;
        if selected != reference_id {
            return Err("The selected note group has changed".into());
        }
        if value == previous {
            return Ok(false);
        }
        let reference = self.active_ref().unwrap_or(&self.current_track().main_ref);
        let mut next = reference.extra.clone();
        next.entry("voice".into())
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or("voice must be an object")?
            .insert(control.key.into(), Value::from(value));
        self.begin(&format!("Adjust Voice {}", control.label));
        let track = self.project.tracks.iter_mut().find(|track| track.id == self.track).expect("selected track exists");
        std::iter::once(&mut track.main_ref)
            .chain(&mut track.groups)
            .find(|reference| reference.id == reference_id)
            .expect("validated reference")
            .extra = next;
        self.finish();
        Ok(true)
    }

    /// Vibrato modulation that notes without their own value use.
    pub fn inherited_vibrato_modulation(&self) -> Result<f64, String> {
        if self.current_track().is_instrumental() {
            return Ok(VIBRATO_MODULATION.initial);
        }
        self.sv1_voice_default(VIBRATO_MODULATION).map(|(_, value)| value)
    }
}
