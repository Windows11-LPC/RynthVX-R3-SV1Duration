use rynthvx::eframe::egui::{CursorIcon, Event, Key, Modifiers, PointerButton, Pos2};
use windows::Win32::{
    Foundation::LPARAM,
    UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_ADD, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DIVIDE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_F1, VK_F12, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN, VK_MENU,
        VK_MULTIPLY, VK_NEXT, VK_NUMPAD0, VK_NUMPAD9, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4,
        VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS,
        VK_PRIOR, VK_RETURN, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
    },
    UI::WindowsAndMessaging::{
        IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_NO, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS,
        IDC_SIZENWSE, IDC_SIZEWE, IDC_WAIT,
    },
};
use windows::core::PCWSTR;

pub fn lparam_pos(lparam: LPARAM, pixels_per_point: f32) -> Pos2 {
    let raw = lparam.0 as u32;
    let x = (raw & 0xffff) as i16 as f32;
    let y = ((raw >> 16) & 0xffff) as i16 as f32;
    Pos2::new(x / pixels_per_point.max(0.1), y / pixels_per_point.max(0.1))
}

pub fn current_modifiers() -> Modifiers {
    let down = |vk: u16| unsafe { (GetKeyState(i32::from(vk)) as u16 & 0x8000) != 0 };
    let ctrl = down(VK_CONTROL.0);
    let shift = down(VK_SHIFT.0);
    let alt = down(VK_MENU.0);
    let _ = VK_LWIN;
    let _ = VK_RWIN;
    let _ = VK_CAPITAL;
    Modifiers {
        alt,
        ctrl,
        shift,
        mac_cmd: false,
        command: ctrl,
    }
}

pub fn vk_to_egui_key(vk: u16) -> Option<Key> {
    Some(match vk {
        x if x == VK_DOWN.0 => Key::ArrowDown,
        x if x == VK_LEFT.0 => Key::ArrowLeft,
        x if x == VK_RIGHT.0 => Key::ArrowRight,
        x if x == VK_UP.0 => Key::ArrowUp,
        x if x == VK_ESCAPE.0 => Key::Escape,
        x if x == VK_TAB.0 => Key::Tab,
        x if x == VK_BACK.0 => Key::Backspace,
        x if x == VK_RETURN.0 => Key::Enter,
        x if x == VK_SPACE.0 => Key::Space,
        x if x == VK_INSERT.0 => Key::Insert,
        x if x == VK_DELETE.0 => Key::Delete,
        x if x == VK_HOME.0 => Key::Home,
        x if x == VK_END.0 => Key::End,
        x if x == VK_PRIOR.0 => Key::PageUp,
        x if x == VK_NEXT.0 => Key::PageDown,
        x if x == VK_OEM_COMMA.0 => Key::Comma,
        x if x == VK_OEM_PERIOD.0 => Key::Period,
        x if x == VK_OEM_MINUS.0 || x == VK_SUBTRACT.0 => Key::Minus,
        x if x == VK_OEM_PLUS.0 || x == VK_ADD.0 => Key::Plus,
        x if x == VK_MULTIPLY.0 => Key::Plus,
        x if x == VK_DIVIDE.0 || x == VK_OEM_2.0 => Key::Slash,
        x if x == VK_OEM_1.0 => Key::Semicolon,
        x if x == VK_OEM_3.0 => Key::Backtick,
        x if x == VK_OEM_4.0 => Key::OpenBracket,
        x if x == VK_OEM_5.0 => Key::Backslash,
        x if x == VK_OEM_6.0 => Key::CloseBracket,
        x if x == VK_OEM_7.0 => Key::Quote,
        0x30..=0x39 => digit_key((vk - 0x30) as u8),
        x if (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&x) => digit_key((x - VK_NUMPAD0.0) as u8),
        0x41..=0x5A => alpha_key((vk - 0x41) as u8),
        x if (VK_F1.0..=VK_F12.0).contains(&x) => f_key((x - VK_F1.0 + 1) as u8),
        _ => return None,
    })
}

fn digit_key(n: u8) -> Key {
    [
        Key::Num0,
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ][usize::from(n)]
}

fn alpha_key(n: u8) -> Key {
    [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
    ][usize::from(n)]
}

fn f_key(n: u8) -> Key {
    [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
    ][usize::from(n - 1)]
}

fn push_clipboard_shortcut_events(
    events: &mut Vec<Event>,
    key: Key,
    pressed: bool,
    modifiers: Modifiers,
) {
    if (modifiers.ctrl || modifiers.command) && !modifiers.alt && pressed {
        match key {
            Key::C => events.push(Event::Copy),
            Key::X => events.push(Event::Cut),
            Key::V => {
                if let Some(text) = read_clipboard_text() {
                    events.push(Event::Paste(text));
                }
            }
            _ => {}
        }
    }
}

pub fn push_key_event(
    events: &mut Vec<Event>,
    vk: u16,
    pressed: bool,
    repeat: bool,
    modifiers: Modifiers,
) {
    let Some(key) = vk_to_egui_key(vk) else {
        return;
    };
    push_clipboard_shortcut_events(events, key, pressed, modifiers);
    events.push(Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat,
        modifiers,
    });
}

pub fn cursor_resource(icon: CursorIcon) -> Option<PCWSTR> {
    Some(match icon {
        CursorIcon::None => return None,
        CursorIcon::Default | CursorIcon::ContextMenu => IDC_ARROW,
        CursorIcon::PointingHand => IDC_HAND,
        CursorIcon::Text | CursorIcon::VerticalText => IDC_IBEAM,
        CursorIcon::Crosshair | CursorIcon::Cell => IDC_CROSS,
        CursorIcon::ResizeHorizontal | CursorIcon::ResizeColumn => IDC_SIZEWE,
        CursorIcon::ResizeVertical | CursorIcon::ResizeRow => IDC_SIZENS,
        CursorIcon::ResizeNwSe => IDC_SIZENWSE,
        CursorIcon::ResizeNeSw => IDC_SIZENESW,
        CursorIcon::AllScroll | CursorIcon::Grab | CursorIcon::Grabbing => IDC_SIZEALL,
        CursorIcon::NotAllowed | CursorIcon::NoDrop => IDC_NO,
        CursorIcon::Wait | CursorIcon::Progress => IDC_WAIT,
        _ => IDC_ARROW,
    })
}

pub fn button_event(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: current_modifiers(),
    }
}

pub fn write_clipboard_text(text: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(text.to_owned());
    }
}

pub fn read_clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok().and_then(|mut cb| cb.get_text().ok())
}

pub fn push_vst3_key_event(
    events: &mut Vec<Event>,
    key: u16,
    key_code: i16,
    pressed: bool,
    modifiers: Modifiers,
) -> bool {
    let egui_key = vst3_key_to_egui_with_modifiers(key, key_code, modifiers);
    let text_ch = if pressed && !modifiers.ctrl && !modifiers.command {
        char::from_u32(u32::from(key)).filter(|c| !c.is_control())
    } else {
        None
    };
    if egui_key.is_none() && text_ch.is_none() {
        return false;
    }
    if let Some(k) = egui_key {
        push_clipboard_shortcut_events(events, k, pressed, modifiers);
        events.push(Event::Key {
            key: k,
            physical_key: Some(k),
            pressed,
            repeat: false,
            modifiers,
        });
    }
    if let Some(ch) = text_ch {
        events.push(Event::Text(ch.to_string()));
    }
    true
}

pub fn vst3_key_to_egui(key: u16, key_code: i16) -> Option<Key> {
    vst3_key_to_egui_with_modifiers(key, key_code, Modifiers::NONE)
}

pub fn vst3_key_to_egui_with_modifiers(
    key: u16,
    key_code: i16,
    modifiers: Modifiers,
) -> Option<Key> {
    match key_code {
        1 => Some(Key::Backspace),
        2 => Some(Key::Tab),
        4 | 19 => Some(Key::Enter),
        6 => Some(Key::Escape),
        7 => Some(Key::Space),
        9 => Some(Key::End),
        10 => Some(Key::Home),
        11 => Some(Key::ArrowLeft),
        12 => Some(Key::ArrowUp),
        13 => Some(Key::ArrowRight),
        14 => Some(Key::ArrowDown),
        15 => Some(Key::PageUp),
        16 => Some(Key::PageDown),
        21 => Some(Key::Insert),
        22 => Some(Key::Delete),
        24..=33 => Some(digit_key((key_code - 24) as u8)),
        34 | 35 => Some(Key::Plus),
        37 => Some(Key::Minus),
        38 => Some(Key::Period),
        39 => Some(Key::Slash),
        40..=51 => Some(f_key((key_code - 39) as u8)),
        57 => Some(Key::Equals),
        _ => match u8::try_from(key) {
            // Hosts on Windows pass ASCII control codes 0x01..=0x1A for Ctrl+A..Ctrl+Z.
            Ok(b @ 1..=26) => {
                let ctrl = modifiers.ctrl || modifiers.command;
                match b {
                    8 if !ctrl => Some(Key::Backspace),
                    9 if !ctrl => Some(Key::Tab),
                    10 | 13 if !ctrl => Some(Key::Enter),
                    _ => Some(alpha_key(b - 1)),
                }
            }
            Ok(b @ b'0'..=b'9') => Some(digit_key(b - b'0')),
            Ok(b @ b'a'..=b'z') => Some(alpha_key(b - b'a')),
            Ok(b @ b'A'..=b'Z') => Some(alpha_key(b - b'A')),
            Ok(b' ') => Some(Key::Space),
            Ok(b',') => Some(Key::Comma),
            Ok(b'.') => Some(Key::Period),
            Ok(b'-') => Some(Key::Minus),
            Ok(b'=') => Some(Key::Equals),
            Ok(b'+') => Some(Key::Plus),
            Ok(b'/' | b'?') => Some(Key::Slash),
            Ok(b';' | b':') => Some(Key::Semicolon),
            Ok(b'`') => Some(Key::Backtick),
            Ok(b'[') => Some(Key::OpenBracket),
            Ok(b'\\') => Some(Key::Backslash),
            Ok(b']') => Some(Key::CloseBracket),
            Ok(b'\'') => Some(Key::Quote),
            _ => None,
        },
    }
}

pub fn vst3_modifiers_to_egui(modifiers: i16) -> Modifiers {
    // Steinberg KeyModifier: Shift = 1, Alternate = 2, Command = 4, Control = 8.
    let ctrl = (modifiers & (4 | 8)) != 0;
    Modifiers {
        shift: (modifiers & 1) != 0,
        alt: (modifiers & 2) != 0,
        ctrl,
        mac_cmd: false,
        command: ctrl,
    }
}

pub fn merge_modifiers(a: Modifiers, b: Modifiers) -> Modifiers {
    let ctrl = a.ctrl || b.ctrl || a.command || b.command;
    Modifiers {
        alt: a.alt || b.alt,
        ctrl,
        shift: a.shift || b.shift,
        mac_cmd: a.mac_cmd || b.mac_cmd,
        command: ctrl,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vst3_modifiers_accept_control_and_command_bits() {
        let ctrl_mod = vst3_modifiers_to_egui(8);
        assert!(ctrl_mod.ctrl && ctrl_mod.command && !ctrl_mod.shift && !ctrl_mod.alt);

        let cmd_mod = vst3_modifiers_to_egui(4);
        assert!(cmd_mod.ctrl && cmd_mod.command);

        let combo = vst3_modifiers_to_egui(1 | 2 | 8);
        assert!(combo.shift && combo.alt && combo.ctrl && combo.command);
    }

    #[test]
    fn vst3_key_maps_ctrl_alpha_and_special_keys() {
        let ctrl = vst3_modifiers_to_egui(8);
        assert_eq!(vst3_key_to_egui_with_modifiers(1, 0, ctrl), Some(Key::A));
        assert_eq!(vst3_key_to_egui_with_modifiers(3, 0, ctrl), Some(Key::C));
        assert_eq!(vst3_key_to_egui_with_modifiers(26, 0, ctrl), Some(Key::Z));
        assert_eq!(vst3_key_to_egui_with_modifiers(1, 0, Modifiers::NONE), Some(Key::A));
        assert_eq!(vst3_key_to_egui(0, 22), Some(Key::Delete));
        assert_eq!(vst3_key_to_egui(0, 21), Some(Key::Insert));
        assert_eq!(vst3_key_to_egui(0, 40), Some(Key::F1));
        assert_eq!(vst3_key_to_egui(0, 51), Some(Key::F12));
    }

    #[test]
    fn vst3_ctrl_a_emits_key_without_text() {
        let mut events = Vec::new();
        let ctrl = vst3_modifiers_to_egui(8);
        assert!(push_vst3_key_event(&mut events, 1, 0, true, ctrl));
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0],
            Event::Key {
                key: Key::A,
                pressed: true,
                modifiers,
                ..
            } if modifiers.ctrl && modifiers.command
        ));

        let mut events = Vec::new();
        assert!(push_vst3_key_event(&mut events, b'a' as u16, 0, true, ctrl));
        assert_eq!(events.len(), 1);

        let mut events = Vec::new();
        assert!(push_vst3_key_event(&mut events, 3, 0, true, ctrl));
        assert!(matches!(events.as_slice(), [Event::Copy, Event::Key { key: Key::C, .. }]));
    }
}
