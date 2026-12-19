use eframe::egui::Modifiers;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WheelModifier {
    #[default]
    None,
    Control,
    Shift,
}
impl WheelModifier {
    pub fn matches(self, modifiers: Modifiers) -> bool {
        !modifiers.alt
            && match self {
                Self::None => !modifiers.ctrl && !modifiers.shift,
                Self::Control => modifiers.ctrl && !modifiers.shift,
                Self::Shift => modifiers.shift && !modifiers.ctrl,
            }
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PastePosition {
    #[default]
    NotSet,
    Playhead,
    ScreenPosition,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupPaste {
    #[default]
    NotSet,
    Linked,
    Copies,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EraseBehavior {
    #[default]
    SetToZero,
    RemovePoints,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportCleanupHandling {
    #[default]
    AlwaysAsk,
    AlwaysCleanUp,
    KeepManual,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorPreferences {
    pub sv1_project_handling: rynthvx::storage::sv1_migration::Sv1ProjectHandling,
    pub import_overlap_handling: ImportCleanupHandling,
    pub musicxml_import_expression: bool,
    pub snap_playhead: bool,
    pub horizontal_navigation: WheelModifier,
    pub horizontal_scroll_speed: f32,
    pub horizontal_navigation_reversed: bool,
    pub horizontal_zoom: WheelModifier,
    pub horizontal_zoom_reversed: bool,
    pub vertical_navigation: WheelModifier,
    pub vertical_navigation_reversed: bool,
    pub two_dimensional_scroll: bool,
    pub paste_position: PastePosition,
    pub default_lyrics: String,
    pub default_rap: bool,
    pub reset_pitch_to_manual: bool,
    pub reset_pitch_from_manual: bool,
    pub play_note_tone: bool,
    pub show_instrument_note_names: bool,
    pub split_lyrics_by_spaces: bool,
    pub group_paste: GroupPaste,
    pub prevent_group_overlap_drag: bool,
    pub prevent_group_overlap_resize: bool,
    pub parameter_erase: EraseBehavior,
    pub auto_insert_anchor_points: bool,
    pub hide_points_freehand: bool,
    pub simplify_freehand_curves: bool,
    pub snap_points_to_zero: bool,
    pub automatic_language_detection: bool,
}
impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            sv1_project_handling: Default::default(),
            import_overlap_handling: Default::default(),
            musicxml_import_expression: true,
            snap_playhead: true,
            horizontal_navigation: WheelModifier::Shift,
            horizontal_scroll_speed: 1.0,
            horizontal_navigation_reversed: false,
            horizontal_zoom: WheelModifier::Control,
            horizontal_zoom_reversed: false,
            vertical_navigation: WheelModifier::None,
            vertical_navigation_reversed: false,
            two_dimensional_scroll: false,
            paste_position: PastePosition::NotSet,
            default_lyrics: "la".into(),
            default_rap: false,
            reset_pitch_to_manual: false,
            reset_pitch_from_manual: true,
            play_note_tone: false,
            show_instrument_note_names: true,
            split_lyrics_by_spaces: false,
            group_paste: GroupPaste::NotSet,
            prevent_group_overlap_drag: false,
            prevent_group_overlap_resize: false,
            parameter_erase: EraseBehavior::SetToZero,
            auto_insert_anchor_points: true,
            hide_points_freehand: true,
            simplify_freehand_curves: false,
            snap_points_to_zero: false,
            automatic_language_detection: false,
        }
    }
}
