mod background;
mod background_notes;
mod canvas;
mod context_menu;
mod gestures;
mod instrument_articulations;
mod keyboard;
mod lyrics;
mod navigation;
mod note_label;
mod phonemes;
mod pitch_anchor;
mod pitch_edit;
mod portrait;
mod rendered;
mod retakes;
mod scale_guide;
mod scene;
mod silence_indicators;
mod toolbar;
pub(crate) mod zoom;
use crate::model::*;
pub use canvas::show;
pub use keyboard::{KeyLabels, KeyboardAudition, begin_keyboard_frame, cancel_audition, end_keyboard_frame,
};
pub use pitch_anchor::{
    AnchorSelection, anchor_delete, anchor_keyboard, anchor_select_all, end_anchor_frame,
};
pub use pitch_anchor::{
    anchor_clear, anchor_copy, anchor_create_points, anchor_cut, anchor_has_selection,
    anchor_paste_text, anchor_snap_to_grid, anchor_transpose,
    sample_pitch_deviation_segments,
};
pub use pitch_edit::end_pitch_frame;
use std::collections::BTreeSet;
pub use toolbar::toolbar;
pub const TOOLBAR_HEIGHT: f32 = 32.0;
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    NoteSelect,
    NoteDraw,
    PitchAnchor,
    PitchDraw,
}
impl Tool {
    pub fn is_pitch(self) -> bool {
        matches!(self, Self::PitchAnchor | Self::PitchDraw)
    }
}
pub struct LyricEdit {
    pub id: EntityId,
    pub text: String,
    pub original: String,
    pub focus: bool,
    pub phonemes: bool,
}
#[derive(Clone, Copy)]
pub enum NoteDrag {
    Move,
    Left,
    Right,
}
pub enum Gesture {
    Rap(Box<crate::ui::lanes::RapGesture>),
    Phoneme(Box<crate::ui::phonemes::PhonemeGesture>),
    Curve(Box<crate::ui::lanes::CurveGesture>),
    Anchor(Box<pitch_anchor::AnchorGesture>),
    Pitch(Box<pitch_edit::PitchGesture>),
    Notes {
        origin_beat: f64,
        origin_pitch: f32,
        notes: Vec<Note>,
        baseline_neighbors: Vec<Note>,
        kind: NoteDrag,
        anchor: i64,
        movement: Option<Box<crate::editor::note_movement::NoteMovement>>,
    },
    Create {
        origin_beat: f64,
        id: EntityId,
        onset: i64,
        baseline_neighbors: Vec<Note>,
    },
    Select {
        origin_beat: f64,
        origin_pitch: f32,
        initial: BTreeSet<EntityId>,
    },
    Parameter {
        lane: u64,
    },
}
