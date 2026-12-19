mod acoustics;
mod articulation;
mod components;
mod ensemble;
mod ensemble_pitch;
pub mod incremental;
mod models;
mod pitch;
mod prepared;
mod parallel;
pub mod progressive;
mod render;
pub mod experimental;
mod acoustic_mix;
pub mod standard;

pub use acoustics::{
    AcousticRender, PreparedRenderAcoustics, StageTimings, prepare_acoustics, synthesize_acoustics,
};
pub use components::PcmComponents;
pub use incremental::synthesize_owner;
pub use prepared::{OwnerSynthesis, PreparedAcoustics, PreparedModelFeatures};
pub use render::{RenderResult, synthesize, synthesize_host_pitch};
pub use pitch::DdsPitchClock;

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum RenderStage {
    Duration,
    Pitch,
    Timbre,
    Vocoder,
}

impl RenderStage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Duration => "Phoneme Duration",
            Self::Pitch => "Pitch",
            Self::Timbre => "Timbre",
            Self::Vocoder => "Vocoder",
        }
    }
}
