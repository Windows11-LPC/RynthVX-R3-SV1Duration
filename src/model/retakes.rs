use super::Extra;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
mod legacy;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetakeSeeds {
    pub duration: u32,
    pub pitch: u32,
    pub timbre: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetakeComponent {
    All,
    PitchAndTimbre,
    Duration,
    Pitch,
    Timbre,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Take {
    pub id: u32,
    pub seed_duration: u32,
    pub seed_pitch: u32,
    pub seed_timbre: u32,
    pub liked: bool,
}

impl Take {
    pub fn seeds(&self) -> RetakeSeeds {
        RetakeSeeds {
            duration: self.seed_duration,
            pitch: self.seed_pitch,
            timbre: self.seed_timbre,
        }
    }

    pub fn rerolled(&self, id: u32, component: RetakeComponent) -> Self {
        let mut take = self.clone();
        take.id = id;
        take.liked = false;
        if matches!(component, RetakeComponent::All | RetakeComponent::Duration) {
            take.seed_duration = fresh_seed(self.seed_duration);
        }
        if matches!(
            component,
            RetakeComponent::All | RetakeComponent::PitchAndTimbre | RetakeComponent::Pitch
        ) {
            take.seed_pitch = fresh_seed(self.seed_pitch);
        }
        if matches!(
            component,
            RetakeComponent::All | RetakeComponent::PitchAndTimbre | RetakeComponent::Timbre
        ) {
            take.seed_timbre = fresh_seed(self.seed_timbre);
        }
        take
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TakeSet {
    pub active_take_id: u32,
    pub takes: Vec<Take>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_data: Option<Value>,
}

impl Default for TakeSet {
    fn default() -> Self {
        Self {
            active_take_id: 0,
            takes: vec![Take::default()],
            script_data: None,
        }
    }
}

impl TakeSet {
    pub fn from_extra(extra: &Extra) -> Result<Self, String> {
        extra
            .get("takes")
            .map_or_else(|| legacy::import(extra), Self::from_value)
    }

    pub fn from_value(value: &Value) -> Result<Self, String> {
        let set: Self = serde_json::from_value(value.clone())
            .map_err(|error| format!("Invalid retake data: {error}"))?;
        set.validate()?;
        Ok(set)
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        if self.takes.is_empty() || self.takes.iter().any(|take| !ids.insert(take.id)) {
            return Err("The retake list is empty or contains duplicate take IDs".into());
        }
        if self.takes.iter().any(|take| take.id > i32::MAX as u32) {
            return Err("Retake ID is out of range".into());
        }
        if !ids.contains(&self.active_take_id) {
            return Err("The current retake does not exist".into());
        }
        if !ids.contains(&0) {
            return Err("The default retake is missing".into());
        }
        Ok(())
    }

    pub fn active(&self) -> &Take {
        self.takes
            .iter()
            .find(|take| take.id == self.active_take_id)
            .expect("validated active take")
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("integer retake data is serializable")
    }

    pub fn write_extra(&self, extra: &mut Extra) {
        extra.insert("takes".into(), self.to_value());
    }

    pub fn select(&mut self, id: u32) -> Result<(), String> {
        if !self.takes.iter().any(|take| take.id == id) {
            return Err(format!("Take {id} does not exist"));
        }
        self.active_take_id = id;
        Ok(())
    }

    /// Returns the adjacent take ID relative to the active take (`direction < 0` previous, `> 0` next).
    pub fn adjacent_id(&self, direction: i32) -> Option<u32> {
        let index = self
            .takes
            .iter()
            .position(|take| take.id == self.active_take_id)?;
        let target = if direction < 0 {
            index.checked_sub(1)?
        } else if direction > 0 {
            index.checked_add(1)?
        } else {
            return Some(self.active_take_id);
        };
        self.takes.get(target).map(|take| take.id)
    }



    pub fn append(&mut self, id: u32, component: RetakeComponent) -> Result<(), String> {
        if id > i32::MAX as u32 {
            return Err("Retake IDs are exhausted".into());
        }
        if self.takes.iter().any(|take| take.id == id) {
            return Err(format!("Take ID {id} already exists"));
        }
        let take = self.active().rerolled(id, component);
        self.takes.push(take);
        self.active_take_id = id;
        Ok(())
    }

    pub fn retain_current(&mut self) {
        self.takes
            .retain(|take| take.id == 0 || take.id == self.active_take_id);
    }


}

fn fresh_seed(previous: u32) -> u32 {
    loop {
        let seed = uuid::Uuid::new_v4().as_u128() as u32;
        if seed != 0 && seed != previous {
            return seed;
        }
    }
}
