use eframe::egui::{Key, Modifiers};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Binding {
    #[serde(with = "key_name")]
    pub key: Key,
    modifiers: u8,
}

impl Binding {
    pub const fn new(key: Key, command: bool, shift: bool, alt: bool) -> Self {
        Self {
            key,
            modifiers: command as u8 | ((shift as u8) << 1) | ((alt as u8) << 2),
        }
    }
    pub fn capture(key: Key, modifiers: Modifiers) -> Self {
        Self {
            key,
            modifiers: u8::from(modifiers.command)
                | (u8::from(modifiers.shift) << 1)
                | (u8::from(modifiers.alt) << 2)
                | (u8::from(modifiers.ctrl && !modifiers.command) << 3),
        }
    }
    pub fn modifiers(self) -> Modifiers {
        Modifiers {
            command: self.modifiers & 1 != 0,
            shift: self.modifiers & 2 != 0,
            alt: self.modifiers & 4 != 0,
            ctrl: self.modifiers & 8 != 0,
            ..Modifiers::NONE
        }
    }
    pub fn matches(self, key: Key, modifiers: Modifiers) -> bool {
        self.key == key && modifiers.matches_exact(self.modifiers())
    }
    /// Modifier keys arrive as their own key presses; they only qualify another key.
    pub fn is_modifier(key: Key) -> bool {
        matches!(
            key,
            Key::ShiftLeft
                | Key::ShiftRight
                | Key::ControlLeft
                | Key::ControlRight
                | Key::AltLeft
                | Key::AltRight
                | Key::SuperLeft
                | Key::SuperRight
        )
    }
    /// The modifiers currently held, as they will prefix a recorded shortcut.
    pub fn modifier_label(modifiers: Modifiers) -> String {
        let mut parts = Self::capture(Key::A, modifiers).modifier_parts();
        parts.push("");
        parts.join("+")
    }
    pub fn label(self) -> String {
        let mut parts = self.modifier_parts();
        parts.push(self.key.name());
        parts.join("+")
    }
    fn modifier_parts(self) -> Vec<&'static str> {
        let mut parts = Vec::new();
        if self.modifiers & 1 != 0 {
            parts.push(if cfg!(target_os = "macos") {
                "⌘"
            } else {
                "Ctrl"
            });
        }
        if self.modifiers & 8 != 0 {
            parts.push("Ctrl");
        }
        if self.modifiers & 2 != 0 {
            parts.push("Shift");
        }
        if self.modifiers & 4 != 0 {
            parts.push("Alt");
        }
        parts
    }
}

mod key_name {
    use eframe::egui::Key;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(key: &Key, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(key.name())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Key, D::Error> {
        let name = String::deserialize(deserializer)?;
        Key::from_name(&name).ok_or_else(|| serde::de::Error::custom("Unknown shortcut key"))
    }
}
