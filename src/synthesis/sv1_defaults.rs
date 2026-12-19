//! R2 voice-level note defaults shown in the Voice panel's "Defaults - Sing
//! Mode" and "Defaults - Manual Mode" sections.

#[derive(Clone, Copy, Debug)]
pub struct Sv1Default {
    pub key: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub initial: f64,
    pub unit: &'static str,
    pub decimals: usize,
}

impl Sv1Default {
    pub fn contains(&self, value: f64) -> bool {
        value.is_finite() && (self.min..=self.max).contains(&value)
    }
}

const fn control(
    key: &'static str,
    label: &'static str,
    (min, max, step): (f64, f64, f64),
    initial: f64,
    unit: &'static str,
    decimals: usize,
) -> Sv1Default {
    Sv1Default {
        key,
        label,
        min,
        max,
        step,
        initial,
        unit,
        decimals,
    }
}

/// Sing Mode switch for the pitch model's improvisation input. R2 stores
/// "default", "true" or "false"; "default" and a missing value mean on.
pub const IMPROVISE_KEY: &str = "improviseAttackRelease";

/// Resolves a stored improvisation switch. Validation has already rejected
/// any other value.
pub fn improvise(value: Option<&serde_json::Value>) -> bool {
    value.and_then(serde_json::Value::as_str) != Some("false")
}

/// Sing Mode default for notes without their own vibrato modulation.
pub const VIBRATO_MODULATION: Sv1Default = control(
    "dF0VbrMod",
    "Vibrato Modulation",
    (0.0, 2.0, 0.01),
    1.0,
    "",
    2,
);

pub const PITCH_TRANSITION: [Sv1Default; 4] = [
    control(
        "tF0Left",
        "Duration Left",
        (0.0, 0.5, 0.005),
        0.07,
        "sec",
        3,
    ),
    control(
        "tF0Right",
        "Duration Right",
        (0.0, 0.5, 0.005),
        0.07,
        "sec",
        3,
    ),
    control("dF0Left", "Depth Left", (-6.0, 6.0, 0.01), 0.15, "smt.", 2),
    control(
        "dF0Right",
        "Depth Right",
        (-6.0, 6.0, 0.01),
        0.15,
        "smt.",
        2,
    ),
];

pub const VIBRATO: [Sv1Default; 5] = [
    control("tF0VbrStart", "Start", (0.0, 1.0, 0.01), 0.25, "sec", 3),
    control("tF0VbrLeft", "Left", (0.02, 0.5, 0.01), 0.2, "sec", 2),
    control("tF0VbrRight", "Right", (0.02, 0.5, 0.01), 0.2, "sec", 2),
    control("dF0Vbr", "Depth", (0.0, 2.0, 0.01), 1.0, "smt.", 2),
    control("fF0Vbr", "Freq", (1.0, 10.0, 0.01), 5.5, "", 2),
];

pub const PITCH_OFFSET: Sv1Default =
    control("tF0Offset", "Offset", (-0.5, 0.5, 0.005), 0.0, "sec", 3);
pub const VIBRATO_PHASE: Sv1Default = control("pF0Vbr", "Phase", (-1.0, 1.0, 0.005), 0.0, "", 3);
/// Per-note STD source-pitch fluctuation, separate from AI pitch and manual
/// vibrato. Exposed in the Notes panel, while the AI manual path ignores it.
pub const JITTER: Sv1Default = control("dF0Jitter", "Jitter", (0.0, 2.0, 0.005), 1.0, "", 3);

pub fn lookup(key: &str) -> Option<Sv1Default> {
    [VIBRATO_MODULATION, PITCH_OFFSET, VIBRATO_PHASE, JITTER]
        .into_iter()
        .chain(PITCH_TRANSITION)
        .chain(VIBRATO)
        .find(|control| control.key == key)
}

/// The R2 value used when neither the note, its group nor its track sets `key`.
pub fn initial(key: &str) -> Option<f64> {
    lookup(key).map(|control| control.initial)
}

/// Resolve a note's STD jitter. An explicit null restores the original contour;
/// it also masks cached automatic attributes, like the other legacy controls.
pub fn note_jitter(
    attributes: &crate::model::Extra,
    extensions: &crate::model::Extra,
) -> Result<f64, String> {
    let generated = extensions.get("systemAttributes").filter(|_| {
        extensions
            .get("instantMode")
            .and_then(serde_json::Value::as_bool)
            != Some(false)
    });
    let value = attributes
        .get(JITTER.key)
        .or_else(|| generated.and_then(|attributes| attributes.get(JITTER.key)))
        .filter(|value| !value.is_null());
    match value {
        None => Ok(JITTER.initial),
        Some(value) => value
            .as_f64()
            .filter(|value| JITTER.contains(*value))
            .ok_or_else(|| "Note jitter must be between 0 and 2".into()),
    }
}
