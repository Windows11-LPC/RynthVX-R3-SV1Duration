use super::Binding;
use eframe::egui::Key;

pub(crate) struct Shortcut {
    pub id: &'static str,
    pub category: &'static str,
    pub label: &'static str,
    pub default: Option<Binding>,
}

macro_rules! shortcut {
    ($id:literal, $category:literal, $label:literal, $key:ident, $command:literal, $shift:literal, $alt:literal) => {
        Shortcut {
            id: $id,
            category: $category,
            label: $label,
            default: Some(Binding::new(Key::$key, $command, $shift, $alt)),
        }
    };
}

macro_rules! unassigned {
    ($id:literal, $category:literal, $label:literal) => {
        Shortcut {
            id: $id,
            category: $category,
            label: $label,
            default: None,
        }
    };
}

pub(crate) const ALL: &[Shortcut] = &[
    shortcut!("new", "File", "New", N, true, false, false),
    shortcut!("open", "File", "Open...", O, true, false, false),
    shortcut!("save", "File", "Save", S, true, false, false),
    shortcut!("save-as", "File", "Save As...", S, true, true, false),
    shortcut!("import", "File", "Import...", I, true, true, false),
    shortcut!("undo", "Edit", "Undo", Z, true, false, false),
    shortcut!("redo", "Edit", "Redo", Y, true, false, false),
    shortcut!(
        "redo-alternate",
        "Edit",
        "Redo (Alternate)",
        Z,
        true,
        true,
        false
    ),
    shortcut!("select-all", "Edit", "Select All", A, true, false, false),
    shortcut!("duplicate", "Edit", "Duplicate", D, true, false, false),
    shortcut!("delete", "Edit", "Delete", Delete, false, false, false),
    shortcut!("lyrics", "Edit", "Insert Lyrics", L, true, false, false),
    shortcut!("mute", "Edit", "Mute / Unmute", M, true, false, false),
    shortcut!(
        "lyrics-left",
        "Edit",
        "Shift Lyrics to the Left",
        ArrowLeft,
        true,
        true,
        false
    ),
    shortcut!(
        "lyrics-right",
        "Edit",
        "Shift Lyrics to the Right",
        ArrowRight,
        true,
        true,
        false
    ),
    shortcut!("snap", "Edit", "Snap to Grid", G, true, false, false),
    shortcut!("transpose", "Edit", "Transpose...", T, true, false, false),
    shortcut!(
        "octave-up",
        "Edit",
        "Raise Octave",
        ArrowUp,
        true,
        false,
        false
    ),
    shortcut!(
        "octave-down",
        "Edit",
        "Lower Octave",
        ArrowDown,
        true,
        false,
        false
    ),
    shortcut!(
        "pitch-up",
        "Edit",
        "Move Up / Raise Pitch",
        ArrowUp,
        false,
        false,
        false
    ),
    shortcut!(
        "pitch-down",
        "Edit",
        "Move Down / Lower Pitch",
        ArrowDown,
        false,
        false,
        false
    ),
    shortcut!(
        "simplify",
        "Parameters",
        "Simplify Parameters",
        S,
        false,
        false,
        true
    ),
    shortcut!(
        "anchors",
        "Parameters",
        "Create Anchor Points",
        A,
        false,
        false,
        true
    ),
    shortcut!(
        "retake",
        "Retakes",
        "Generate a New Take",
        T,
        false,
        false,
        true
    ),
    shortcut!(
        "prune-retakes",
        "Retakes",
        "Crop to Active Takes",
        T,
        false,
        true,
        true
    ),
    shortcut!(
        "play",
        "Transport",
        "Play / Pause",
        Space,
        false,
        false,
        false
    ),
    shortcut!("stop", "Transport", "Stop", Space, true, false, false),
    shortcut!("record", "Transport", "Record MIDI", R, false, false, false),
    shortcut!(
        "end",
        "Transport",
        "Seek to the End",
        End,
        true,
        false,
        false
    ),
    shortcut!("loop", "Transport", "Loop Playback", L, false, false, true),
    shortcut!("metronome", "Transport", "Metronome", M, false, false, true),
    shortcut!(
        "left",
        "Navigation",
        "Move Left / Move Playhead Backward",
        ArrowLeft,
        false,
        false,
        false
    ),
    shortcut!(
        "right",
        "Navigation",
        "Move Right / Move Playhead Forward",
        ArrowRight,
        false,
        false,
        false
    ),
    shortcut!(
        "note-panel",
        "Tools",
        "Note Properties Panel",
        B,
        true,
        false,
        false
    ),
    shortcut!(
        "select-tool",
        "Tools",
        "Selection Tool",
        Num1,
        false,
        false,
        true
    ),
    shortcut!(
        "draw-tool",
        "Tools",
        "Pencil Tool",
        Num2,
        false,
        false,
        true
    ),
    shortcut!(
        "anchor-tool",
        "Tools",
        "Pitch Anchor Tool",
        Num3,
        false,
        false,
        true
    ),
    shortcut!(
        "pitch-tool",
        "Tools",
        "Pitch Drawing Tool",
        Num4,
        false,
        false,
        true
    ),
    unassigned!("art-clear", "Articulation", "Clear Articulations"),
    unassigned!("art-smart", "Articulation", "Smart Articulations"),
    unassigned!("art-trill", "Articulation", "Trill"),
    unassigned!("art-trill-interval", "Articulation", "Switch Trill Interval"),
    shortcut!("art-toggle-staccato", "Articulation", "Articulation: Staccato", S, false, false, false),
    shortcut!("art-toggle-tenuto", "Articulation", "Articulation: Tenuto", T, false, false, false),
    shortcut!("art-toggle-accent", "Articulation", "Articulation: Accent", A, false, false, false),
    shortcut!("art-toggle-slur", "Articulation", "Articulation: Slur", S, false, true, false),
    shortcut!("art-toggle-portamento", "Articulation", "Articulation: Portamento", P, false, false, false),
    shortcut!("art-toggle-tremolo", "Articulation", "Articulation: Tremolo", M, false, false, false),
    shortcut!("art-toggle-breath", "Articulation", "Articulation: Breath", B, false, false, false),
    shortcut!("art-toggle-harmonics", "Articulation", "Articulation: Harmonics", H, false, false, false),
    shortcut!("art-toggle-scoop", "Articulation", "Articulation: Scoop", C, false, false, false),
    shortcut!("art-toggle-doit", "Articulation", "Articulation: Doit", D, false, false, false),
    shortcut!("art-toggle-fall", "Articulation", "Articulation: Fall", F, false, false, false),
    shortcut!("art-toggle-stopped", "Articulation", "Articulation: Stopped", G, false, false, false),
    unassigned!("art-tech-arco", "Articulation", "Technique: Arco"),
    unassigned!("art-tech-c-legno", "Articulation", "Technique: C. Legno"),
    unassigned!("art-tech-pizz", "Articulation", "Technique: Pizz."),
    unassigned!("art-tech-fingerb", "Articulation", "Technique: Fingerb."),
    unassigned!("art-tech-center", "Articulation", "Technique: Center"),
    unassigned!("art-tech-bridge", "Articulation", "Technique: Bridge"),
    unassigned!("art-tech-open", "Articulation", "Technique: Open"),
    unassigned!("art-tech-straight", "Articulation", "Technique: Straight"),
    unassigned!("art-tech-cup", "Articulation", "Technique: Cup"),
    unassigned!("art-tech-stem", "Articulation", "Technique: Stem"),
    unassigned!("art-tech-senza-sordino", "Articulation", "Technique: Senza Sordino"),
    unassigned!("art-tech-con-sordino", "Articulation", "Technique: Con Sordino"),
];
