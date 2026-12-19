//! A miniature, painted mock-up of the editor in a palette's colors. Used as the
//! thumbnail of built-in presets and of custom themes saved without a screenshot.

use crate::ui::theme::palette::{Palette, Tokens, rgb};
use eframe::egui::*;

pub(super) fn paint(painter: &Painter, rect: Rect, palette: Palette) {
    let t = Tokens::resolve(palette);
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let (w, h) = (rect.width(), rect.height());
    let at = |x: f32, y: f32| pos2(rect.left() + x * w, rect.top() + y * h);
    let span = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at(x0, y0), at(x1, y1));
    painter.rect_filled(rect, 0, t.background);

    // Menu bar and transport.
    for (index, width) in [0.05, 0.05, 0.05, 0.06, 0.04].into_iter().enumerate() {
        let x = 0.02 + index as f32 * 0.075;
        painter.rect_filled(span(x, 0.025, x + width, 0.045), 1, t.muted);
    }
    let transport = span(0.0, 0.07, 1.0, 0.16);
    painter.rect_filled(transport, 0, t.background);
    for index in 0..4 {
        let x = 0.34 + index as f32 * 0.05;
        painter.rect_filled(span(x, 0.09, x + 0.04, 0.14), 2, t.button);
    }
    painter.circle_filled(at(0.565, 0.115), h * 0.022, rgb(palette.voice_accent));
    painter.rect_filled(span(0.62, 0.09, 0.78, 0.14), 2, t.canvas);

    // Side panel.
    let side = span(0.012, 0.18, 0.24, 0.985);
    painter.rect_filled(side, 2, t.panel);
    for row in 0..6 {
        let y = 0.22 + row as f32 * 0.075;
        painter.rect_filled(span(0.03, y, 0.11, y + 0.018), 1, t.muted);
        painter.rect_filled(span(0.13, y - 0.008, 0.225, y + 0.03), 2, t.button);
    }
    painter.rect_filled(span(0.03, 0.70, 0.225, 0.74), 2, rgb(palette.voice_accent).gamma_multiply(0.85));
    painter.rect_filled(span(0.03, 0.78, 0.18, 0.80), 1, t.text);

    // Arrangement strip with clips.
    let arrangement = span(0.25, 0.18, 0.988, 0.36);
    painter.rect_filled(arrangement, 2, t.canvas);
    painter.rect_filled(span(0.25, 0.18, 0.33, 0.36), 0, t.panel);
    for (lane, accent) in [(0.0, palette.voice_accent), (1.0, palette.instrument_accent)] {
        let y = 0.205 + lane * 0.075;
        painter.rect_filled(span(0.36, y, 0.62, y + 0.055), 2, rgb(accent).gamma_multiply(0.75));
        painter.rect_filled(span(0.66, y, 0.9, y + 0.055), 2, rgb(accent).gamma_multiply(0.75));
    }

    // Piano roll: keys, rows, grid lines and notes.
    let roll = span(0.25, 0.38, 0.988, 0.985);
    let keys = Rect::from_min_max(roll.min, pos2(roll.left() + w * 0.045, roll.bottom()));
    let rows = 14;
    let row_height = roll.height() / rows as f32;
    painter.rect_filled(keys, 0, t.white_key);
    for row in 0..rows {
        let y = roll.top() + row as f32 * row_height;
        let black = matches!(row % 12, 1 | 3 | 6 | 8 | 10);
        let lane = Rect::from_min_max(pos2(keys.right(), y), pos2(roll.right(), y + row_height));
        painter.rect_filled(lane, 0, if black { t.black_row } else { t.row });
        painter.hline(lane.x_range(), y, Stroke::new(0.5, t.row_line));
        if black {
            let key = Rect::from_min_max(pos2(keys.left(), y + 0.5), pos2(keys.left() + keys.width() * 0.6, y + row_height - 0.5));
            painter.rect_filled(key, 1, t.black_key);
        } else {
            painter.hline(keys.x_range(), y, Stroke::new(0.5, t.white_key_edge));
        }
    }
    for beat in 0..16 {
        let x = keys.right() + (roll.right() - keys.right()) * beat as f32 / 16.0;
        let color = if beat % 4 == 0 { t.bar_line } else { t.beat_line };
        painter.vline(x, roll.y_range(), Stroke::new(if beat % 4 == 0 { 1.0 } else { 0.5 }, color));
    }
    let lane_width = roll.right() - keys.right();
    for (start, length, row) in [(0.06, 0.16, 6), (0.25, 0.1, 4), (0.37, 0.2, 5), (0.6, 0.12, 3), (0.75, 0.18, 7)] {
        let x = keys.right() + lane_width * start;
        let y = roll.top() + row as f32 * row_height;
        let note = Rect::from_min_size(pos2(x, y + 0.5), vec2(lane_width * length, row_height - 1.0));
        painter.rect_filled(note, 1.5, rgb(palette.voice_accent).lerp_to_gamma(Color32::BLACK, 0.3));
        painter.rect_stroke(note, 1.5, Stroke::new(0.6, rgb(palette.voice_accent)), StrokeKind::Inside);
    }
    painter.rect_stroke(roll, 2, Stroke::new(0.5, t.edge), StrokeKind::Inside);
}
