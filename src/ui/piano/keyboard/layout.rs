use super::decoration::KeyboardDecoration;
use crate::ui::{
    scale::ScaleGuide,
    theme::{BLACK_KEY, WHITE_KEY, WHITE_KEY_EDGE},
};
use eframe::egui::*;

// FL's physical keyboard partitions an octave at 1.5/2-row white-key
// boundaries. E/F and B/C meet directly; black keys straddle the other joins.
const WHITE_BOUNDARIES: [f32; 8] = [0.0, 1.5, 3.5, 5.0, 6.5, 8.5, 10.5, 12.0];

pub(in crate::ui::piano) fn white_index(pitch: i32) -> Option<i32> {
    match pitch.rem_euclid(12) {
        0 => Some(0),
        2 => Some(1),
        4 => Some(2),
        5 => Some(3),
        7 => Some(4),
        9 => Some(5),
        11 => Some(6),
        _ => None,
    }
}

pub(super) struct Key {
    pub pitch: i32,
    pub rect: Rect,
}

pub(super) struct KeyboardLayout {
    pub rect: Rect,
    white: Vec<Key>,
    black: Vec<Key>,
}

impl KeyboardLayout {
    pub fn new(all: Rect, canvas: Rect, top_pitch: f32, row_height: f32) -> Self {
        let rect = Rect::from_min_max(
            pos2(all.left(), canvas.top()),
            pos2(canvas.left(), canvas.bottom()),
        );
        let mut keyboard = Self {
            rect,
            white: Vec::new(),
            black: Vec::new(),
        };
        let black_width = ((rect.width() - 4.0) * (2.0 / 3.0)).max(1.0);
        let count = (canvas.height() / row_height).ceil() as i32 + 2;
        for row in -2..count {
            let pitch = top_pitch.floor() as i32 - row;
            let y = canvas.top() + (top_pitch - pitch as f32) * row_height;
            let index = white_index(pitch);
            let key = if let Some(index) = index {
                let octave_c = pitch.div_euclid(12) * 12;
                let octave_bottom = canvas.top() + (top_pitch - octave_c as f32 + 1.0) * row_height;
                let bottom = octave_bottom - WHITE_BOUNDARIES[index as usize] * row_height;
                let top = octave_bottom - WHITE_BOUNDARIES[index as usize + 1] * row_height;
                Rect::from_min_max(pos2(all.left(), top), pos2(canvas.left(), bottom))
            } else {
                Rect::from_min_size(pos2(all.left(), y), vec2(black_width, row_height.max(8.0)))
            };
            let key = Key {
                pitch,
                rect: key,
            };
            if index.is_some() {
                keyboard.white.push(key);
            } else {
                keyboard.black.push(key);
            }
        }
        keyboard
    }

    pub fn hit(&self, point: Pos2) -> Option<u8> {
        if !self.rect.contains(point) {
            return None;
        }
        self.black
            .iter()
            .chain(&self.white)
            .find(|key| key.rect.contains(point))
            .filter(|key| (0..=127).contains(&key.pitch))
            .map(|key| key.pitch as u8)
    }

    pub fn draw(
        &self,
        ui: &Ui,
        active: [u64; 2],
        scale: ScaleGuide,
        accent: Color32,
        key_labels: super::KeyLabels,
    ) {
        let painter = ui
            .painter()
            .with_clip_rect(self.rect.intersect(ui.clip_rect()));
        painter.rect_filled(self.rect, 0, WHITE_KEY());
        let decoration = KeyboardDecoration::new(scale, accent, key_labels);
        let separator = WHITE_KEY_EDGE().lerp_to_gamma(BLACK_KEY(), 0.5);
        let fill = |key: &Key, normal| {
            if super::is_auditioned(active, key.pitch) {
                accent
            } else {
                normal
            }
        };
        for key in &self.white {
            painter.rect_filled(key.rect, 0, fill(key, WHITE_KEY()));
            decoration.draw(&painter, key, false, CornerRadius::ZERO);
            painter.hline(
                key.rect.x_range(),
                key.rect.bottom(),
                Stroke::new(1.0, separator),
            );
        }
        for key in &self.black {
            let rounding = CornerRadius {
                nw: 0,
                ne: 2,
                sw: 0,
                se: 2,
            };
            painter.rect_filled(key.rect, rounding, fill(key, BLACK_KEY()));
            painter.rect_stroke(
                key.rect,
                rounding,
                Stroke::new(1.0, separator),
                StrokeKind::Inside,
            );
            decoration.draw(&painter, key, true, rounding);
        }
    }
}
