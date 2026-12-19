use super::Editor;
use crate::model::{Extra, Meter, Tempo};

impl Editor {
    pub fn delete_tempo(&mut self, position: i64) {
        if position <= 0 {
            return;
        }
        let Ok(index) = self
            .project
            .time
            .tempo
            .binary_search_by_key(&position, |t| t.position)
        else {
            return;
        };
        self.begin("Delete Tempo");
        self.project.time.tempo.remove(index);
        self.finish();
    }

    pub fn delete_meter(&mut self, index: i32) {
        if index <= 0 {
            return;
        }
        let Ok(slot) = self
            .project
            .time
            .meter
            .binary_search_by_key(&index, |m| m.index)
        else {
            return;
        };
        self.begin("Delete Time Signature");
        self.project.time.meter.remove(slot);
        self.finish();
    }

    pub fn set_tempo(&mut self, position: i64, bpm: f64) -> Result<(), String> {
        if position < 0 || !bpm.is_finite() || bpm <= 0.0 {
            return Err("Tempo position must be nonnegative and BPM must be finite and greater than 0".into());
        }
        let slot = self
            .project
            .time
            .tempo
            .binary_search_by_key(&position, |t| t.position);
        self.begin(if slot.is_ok() {
            "Edit Tempo"
        } else {
            "Insert Tempo"
        });
        match slot {
            Ok(index) => self.project.time.tempo[index].bpm = bpm,
            Err(index) => self.project.time.tempo.insert(
                index,
                Tempo {
                    position,
                    bpm,
                    extra: Extra::new(),
                },
            ),
        }
        self.finish();
        Ok(())
    }

    pub fn set_meter(
        &mut self,
        index: i32,
        numerator: u32,
        denominator: u32,
    ) -> Result<(), String> {
        if index < 0
            || !(1..=64).contains(&numerator)
            || !denominator.is_power_of_two()
            || denominator > 64
        {
            return Err("The time-signature numerator must be 1-64 and the denominator must be 1, 2, 4, 8, 16, 32, or 64".into());
        }
        let slot = self
            .project
            .time
            .meter
            .binary_search_by_key(&index, |m| m.index);
        self.begin(if slot.is_ok() {
            "Edit Time Signature"
        } else {
            "Insert Time Signature"
        });
        match slot {
            Ok(slot) => {
                self.project.time.meter[slot].numerator = numerator;
                self.project.time.meter[slot].denominator = denominator;
            }
            Err(slot) => self.project.time.meter.insert(
                slot,
                Meter {
                    index,
                    numerator,
                    denominator,
                    extra: Extra::new(),
                },
            ),
        }
        self.finish();
        Ok(())
    }
}
