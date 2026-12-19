use super::{Viewport, x_at};
use crate::{
    model::{TimeAxis, beats},
    ui::theme::{BAR_LINE, BEAT_LINE, EDGE, SUBDIVISION_LINE, TEXT},
};
use eframe::egui::*;

/// Bars up to the visible end, preceded by bars of the first meter when the
/// view starts before the project origin.
fn visible_bars(rect: Rect, view: &Viewport, time: &TimeAxis) -> Vec<(f64, i32, u32, u32)> {
    let first = &time.meter[0];
    let length = f64::from(first.numerator) * 4.0 / f64::from(first.denominator);
    let before = if view.start < 0.0 { (-view.start / length).ceil() as i32 } else { 0 };
    let mut bars: Vec<_> = (1..=before)
        .rev()
        .map(|k| (-f64::from(k) * length, -k, first.numerator, first.denominator))
        .collect();
    bars.extend(time.bars(visible_end(rect, view) + 1.0));
    bars
}

fn visible_end(rect: Rect, view: &Viewport) -> f64 {
    view.start + rect.width() as f64 / view.beat_width as f64
}

fn visible_steps(rect: Rect, view: &Viewport, step: f64) -> impl Iterator<Item = f64> {
    let mut step = step;
    while step * f64::from(view.beat_width) < 12.0 {
        step *= 2.0;
    }
    let start = (view.start / step).floor() as i64;
    let count = ((visible_end(rect, view) - view.start) / step).ceil() as i64 + 2;
    (start..start + count).map(move |i| i as f64 * step)
}

/// Snaps vertical hairlines to physical pixel centers so scroll offset does not vary stroke width.
fn snap_vline_x(painter: &Painter, x: f32) -> f32 {
    let ppp = painter.ctx().pixels_per_point();
    ((x * ppp).round() + 0.5) / ppp
}

pub fn grid(ui: &Ui, rect: Rect, view: &Viewport, time: &TimeAxis, step: f64) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if view.beat_width >= 12.0 {
        for beat in visible_steps(rect, view, step) {
            let whole = (beat - beat.round()).abs() < 1e-5;
            painter.vline(
                snap_vline_x(&painter, x_at(rect, view, beat)),
                rect.y_range(),
                Stroke::new(
                    if whole { 1.0 } else { 0.75 },
                    if whole { BEAT_LINE() } else { SUBDIVISION_LINE() },
                ),
            );
        }
    }
    let bars = visible_bars(rect, view, time);
    let stride = bar_stride(&bars, view, 12.0);
    for (beat, index, _, _) in bars {
        if index.rem_euclid(stride) == 0 {
            painter.vline(
                snap_vline_x(&painter, x_at(rect, view, beat)),
                rect.y_range(),
                Stroke::new(1.0, BAR_LINE()),
            );
        }
    }
}

pub fn draw_ruler(ui: &Ui, rect: Rect, view: &Viewport, time: &TimeAxis, step: f64) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));

    let baseline = rect.bottom();
    if view.beat_width >= 12.0 {
        for beat in visible_steps(rect, view, step) {
            painter.vline(
                snap_vline_x(&painter, x_at(rect, view, beat)),
                baseline - 16.0..=baseline,
                Stroke::new(1.0, BEAT_LINE()),
            );
        }
    }
    let bars = visible_bars(rect, view, time);
    let last_number = bars.last().map_or(1, |(_, index, _, _)| index + 1);
    let label_width = painter
        .layout_no_wrap(last_number.to_string(), FontId::proportional(12.0), TEXT())
        .size().x;
    let label_stride = bar_stride(&bars, view, label_width + 14.0);
    let line_stride = bar_stride(&bars, view, 12.0);
    for (beat, index, _, _) in bars {
        let x = x_at(rect, view, beat);
        if index.rem_euclid(line_stride) == 0 {
            let top = if index.rem_euclid(label_stride) == 0 { rect.top() + 8.0 } else { baseline - 16.0 };
            painter.vline(snap_vline_x(&painter, x), top..=baseline, Stroke::new(1.0, BAR_LINE()));
        }
        if index.rem_euclid(label_stride) != 0 {
            continue;
        }
        let text =
            painter.layout_no_wrap((index + 1).to_string(), FontId::proportional(12.0), TEXT());
        let pos = pos2(x + 7.0, rect.top() + 7.0);
        if Rect::from_min_size(pos, text.size()).intersects(painter.clip_rect()) {
            painter.galley(pos, text, TEXT());
        }
    }
    painter.hline(rect.x_range(), baseline, Stroke::new(1.0, EDGE()));
}

fn bar_stride(bars: &[(f64, i32, u32, u32)], view: &Viewport, minimum_spacing: f32) -> i32 {
    let minimum_bar_width = bars.iter()
        .filter(|(beat, _, numerator, denominator)| {
            *beat + f64::from(*numerator) * 4.0 / f64::from(*denominator) >= view.start
        })
        .map(|(_, _, numerator, denominator)| {
            *numerator as f32 * 4.0 / *denominator as f32 * view.beat_width
        })
        .reduce(f32::min)
        .unwrap_or(view.beat_width * 4.0);
    let mut stride = 1_i32;
    while minimum_bar_width * (stride as f32) < minimum_spacing {
        stride *= 2;
    }
    stride
}

pub fn playhead_line(ui: &Ui, rect: Rect, view: &Viewport, position: i64) {
    let x = x_at(rect, view, beats(position));
    ui.painter()
        .with_clip_rect(rect.intersect(ui.clip_rect()))
        .vline(x, rect.y_range(), Stroke::new(1.0, TEXT()));
}

pub fn playhead(ui: &Ui, rect: Rect, baseline: f32, view: &Viewport, position: i64) {
    playhead_color(ui,rect,baseline,view,position,TEXT());
}

pub fn hover_playhead(ui: &Ui, rect: Rect, baseline: f32, view: &Viewport, position: i64) {
    playhead_color(ui,rect,baseline,view,position,
        Color32::from_rgba_unmultiplied(TEXT().r(),TEXT().g(),TEXT().b(),128));
}

fn playhead_color(ui: &Ui, rect: Rect, baseline: f32, view: &Viewport, position: i64, color: Color32) {
    let x = x_at(rect, view, beats(position));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.vline(x,baseline..=rect.bottom(),Stroke::new(1.0,color));
    let top = baseline - 14.0;
    painter.rect_filled(
        Rect::from_min_size(pos2(x - 4.0, top), vec2(8.0, 9.0)),
        CornerRadius {
            nw: 1,
            ne: 1,
            sw: 0,
            se: 0,
        },
        color,
    );
    painter.add(Shape::convex_polygon(
        vec![
            pos2(x - 4.0, top + 8.0),
            pos2(x + 4.0, top + 8.0),
            pos2(x + 4.0, top + 9.0),
            pos2(x, baseline),
            pos2(x - 4.0, top + 9.0),
        ],
        color,
        Stroke::NONE,
    ));
}
