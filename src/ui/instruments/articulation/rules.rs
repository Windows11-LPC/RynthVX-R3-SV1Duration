//! R3 note articulation layout and interaction rules.
use crate::ui::icons::Icon;
use std::collections::HashSet;

/// Toggle buttons in R3 toolbar order: (name, icon, description).
pub const TOGGLES: [(&str, Icon, &str); 13] = [
    ("Staccato", Icon::Staccato, "Short, detached"),
    ("Tenuto", Icon::Tenuto, "Held full length"),
    ("Accent", Icon::Accent, "Strong attack"),
    ("Slur", Icon::Slur, "Smooth, connected"),
    ("Portamento", Icon::Portamento, "Bold pitch slide"),
    ("Tremolo", Icon::Tremolo, "Rapid repeats"),
    ("Breath", Icon::Breath, "Long rest before note"),
    ("Harmonics", Icon::Harmonics, "Harmonic overtone"),
    ("Scoop", Icon::Scoop, "Rising pitch before note"),
    ("Doit", Icon::Doit, "Rising pitch after note"),
    ("Fall", Icon::Fall, "Falling pitch"),
    ("Stopped", Icon::Stopped, "Fingered, not open"),
    ("Trill", Icon::Trill, "Rapid alternating notes"),
];

/// A technique dropdown. Its default item is never stored on a note.
pub struct Group {
    pub label: &'static str,
    pub default: &'static str,
    pub items: &'static [(&'static str, &'static str)],
}

/// Dropdown groups in R3 order, items in R3 order: (name, description).
pub const GROUPS: [Group; 4] = [
    Group { label: "Technique_Style", default: "Arco", items: &[
        ("Arco", "Bowed in the ordinary way"),
        ("C. Legno", "Struck with the wood of the bow"),
        ("Pizz.", "Plucked with the fingers"),
    ]},
    Group { label: "Technique_Position", default: "Center", items: &[
        ("Fingerb.", "Bowed over the fingerboard (sul tasto)"),
        ("Center", "Bowed midway between fingerboard and bridge"),
        ("Bridge", "Bowed close to the bridge (sul ponticello)"),
    ]},
    Group { label: "Technique_Mute", default: "Open", items: &[
        ("Open", "Played with no mute"),
        ("Straight", "Straight mute, bright and cutting"),
        ("Cup", "Cup mute, soft and rounded"),
        ("Stem", "Stem mute, nasal and buzzing"),
    ]},
    Group { label: "Technique_Mute", default: "Senza Sordino", items: &[
        ("Senza Sordino", "Played with no mute"),
        ("Con Sordino", "Played with the mute attached, softer and veiled"),
    ]},
];

/// Mutually exclusive sets outside the dropdown groups: once a member is on a selected note,
/// every other member is unavailable.
const EXCLUSIVE: [&[&str]; 20] = [
    &["Staccato", "Trill Minor", "Trill Major"],
    &["Tremolo", "Slur"],
    &["Tremolo", "Staccato"],
    &["Tremolo", "Trill Minor", "Trill Major"],
    &["Tremolo", "Portamento"],
    &["Pizz.", "Slur"],
    &["Pizz.", "Trill Minor", "Trill Major"],
    &["Pizz.", "Tremolo"],
    &["Pizz.", "Harmonics"],
    &["C. Legno", "Slur"],
    &["C. Legno", "Staccato"],
    &["C. Legno", "Tenuto"],
    &["C. Legno", "Trill Minor", "Trill Major"],
    &["C. Legno", "Portamento"],
    &["C. Legno", "Fall", "Doit", "Scoop"],
    &["C. Legno", "Tremolo"],
    &["C. Legno", "Harmonics"],
    &["Fingerb.", "Bridge", "Harmonics"],
    &["Fingerb.", "Bridge", "Pizz."],
    &["Fingerb.", "Bridge", "C. Legno"],
];

/// Turning on the first articulation also turns on the second.
pub const IMPLIES: [(&str, &str); 1] = [("Fall", "Accent")];

/// Stored names a button stands for.
pub fn stored(name: &'static str) -> Vec<&'static str> {
    if name == "Trill" { vec!["Trill Minor", "Trill Major"] } else { vec![name] }
}

/// Names made unavailable by articulations already on the selected notes.
pub fn blocked(active: &HashSet<String>) -> HashSet<&'static str> {
    let mut out = HashSet::new();
    for set in EXCLUSIVE {
        if set.iter().any(|n| active.contains(*n)) {
            out.extend(set.iter().filter(|n| !active.contains(**n)));
        }
    }
    out
}
