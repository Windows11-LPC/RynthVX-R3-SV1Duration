//! Hover control hints rendered with the desktop callout styling when enabled in preferences.

use crate::app::App;
use eframe::egui::*;

const HOVER_DELAY_SECS: f64 = 0.5;
const SWITCH_GRACE_SECS: f64 = 0.5;
const MAX_CONTENT_WIDTH: f32 = 280.0;
const PAD_X: f32 = 16.0;
const PAD_TOP: f32 = 13.0;
const PAD_BOTTOM: f32 = 13.0;
const TITLE_BODY_GAP: f32 = 6.0;
const TITLE_KEYCAP_GAP: f32 = 12.0;
const KEYCAP_GAP: f32 = 4.0;
const KEYCAP_MIN_W: f32 = 20.0;
const KEYCAP_H: f32 = 20.0;
const KEYCAP_PAD_X: f32 = 6.0;
const CORNER_RADIUS: f32 = 5.0;
const ARROW_DEPTH: f32 = 9.0;
const ARROW_HALF_BASE: f32 = 7.0;
const EDGE_MARGIN: f32 = 8.0;

const BUBBLE_FILL: Color32 = Color32::from_rgb(207, 207, 207);
const TEXT_COLOR: Color32 = Color32::from_rgb(29, 29, 31);
const BORDER_AND_KEYCAP: Color32 = Color32::from_black_alpha(51);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hint {
    pub title: &'static str,
    pub shortcut: &'static str,
    pub body: &'static str,
}

impl Hint {
    pub(crate) const fn new(
        title: &'static str,
        shortcut: &'static str,
        body: &'static str,
    ) -> Self {
        Self {
            title,
            shortcut,
            body,
        }
    }
}

pub(crate) const fn hint(title: &'static str, body: &'static str) -> Hint {
    Hint::new(title, "", body)
}

pub(crate) const fn hint_with_shortcut(
    title: &'static str,
    shortcut: &'static str,
    body: &'static str,
) -> Hint {
    Hint::new(title, shortcut, body)
}

#[derive(Clone)]
struct PendingHint {
    id: Id,
    rect: Rect,
    hint: Hint,
}

#[derive(Clone, Default)]
struct FrameCapture {
    hovered: Option<PendingHint>,
}

#[derive(Clone, Default)]
struct HintState {
    hovered_id: Option<Id>,
    hover_since: f64,
    visible_id: Option<Id>,
    last_hidden_at: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArrowEdge {
    Top,
    Bottom,
    Left,
    Right,
}

fn capture_id() -> Id {
    Id::new("control-hint-frame-capture")
}

fn state_id() -> Id {
    Id::new("control-hint-timing-state")
}

/// Records `hint` as the active hover candidate when `response` is hovered.
pub(crate) fn register(ui: &Ui, response: &Response, hint: Hint) {
    if hint.title.is_empty() && hint.body.is_empty() {
        return;
    }
    if !response.hovered() || ui.ctx().input(|i| i.pointer.hover_pos().is_none()) {
        return;
    }
    let candidate = PendingHint {
        id: response.id,
        rect: response.rect,
        hint,
    };
    ui.ctx().data_mut(|data| {
        let mut capture = data.get_temp::<FrameCapture>(capture_id()).unwrap_or_default();
        capture.hovered = Some(candidate);
        data.insert_temp(capture_id(), capture);
    });
}

pub(crate) trait ResponseHintExt {
    fn control_hint(self, ui: &Ui, hint: Hint) -> Self;
}

impl ResponseHintExt for Response {
    fn control_hint(self, ui: &Ui, hint: Hint) -> Self {
        register(ui, &self, hint);
        self
    }
}

/// Evaluates hover timing and paints the control-hint callout above the workspace if active.
pub(crate) fn show(app: &App, ctx: &Context) {
    let pending = ctx.data_mut(|data| {
        let capture = data.get_temp::<FrameCapture>(capture_id()).unwrap_or_default();
        data.insert_temp(capture_id(), FrameCapture::default());
        capture.hovered
    });

    let mut state = ctx
        .data(|data| data.get_temp::<HintState>(state_id()))
        .unwrap_or_default();
    let now = ctx.input(|i| i.time);

    let blocked = !app.preferences.control_hints
        || !ctx.input(|i| i.focused)
        || ctx.input(|i| i.pointer.any_down())
        || Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
        || app.editor.is_editing();

    let Some(candidate) = pending.filter(|_| !blocked) else {
        hide_active(&mut state, now);
        ctx.data_mut(|data| data.insert_temp(state_id(), state));
        return;
    };

    if state.hovered_id != Some(candidate.id) {
        state.hovered_id = Some(candidate.id);
        state.hover_since = now;
    }

    let delay = if should_show_immediately(&state, candidate.id, now) {
        0.0
    } else {
        HOVER_DELAY_SECS
    };
    let elapsed = (now - state.hover_since).max(0.0);
    if elapsed >= delay {
        state.visible_id = Some(candidate.id);
        paint_callout(ctx, &candidate);
    } else {
        if state.visible_id.is_some() {
            state.visible_id = None;
            state.last_hidden_at = Some(now);
        }
        let remaining = (delay - elapsed).max(0.016);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
    }

    ctx.data_mut(|data| data.insert_temp(state_id(), state));
}

fn hide_active(state: &mut HintState, now: f64) {
    state.hovered_id = None;
    if state.visible_id.take().is_some() {
        state.last_hidden_at = Some(now);
    }
}

fn should_show_immediately(state: &HintState, target: Id, now: f64) -> bool {
    state.visible_id == Some(target)
        || state.visible_id.is_some()
        || state
            .last_hidden_at
            .is_some_and(|hidden| now - hidden <= SWITCH_GRACE_SECS)
}

pub(crate) fn shortcut_caps(ctx: &Context, shortcut: &str) -> Vec<String> {
    if shortcut.trim().is_empty() {
        return Vec::new();
    }
    let resolved = crate::ui::shortcuts::menu_label(ctx, shortcut);
    let source = if resolved.trim().is_empty() {
        shortcut.to_owned()
    } else {
        resolved
    };
    source
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn paint_callout(ctx: &Context, candidate: &PendingHint) {
    let title = crate::i18n::t(candidate.hint.title);
    let body = crate::i18n::t(candidate.hint.body);
    let caps = shortcut_caps(ctx, candidate.hint.shortcut);

    let title_font = FontId::new(13.0, FontFamily::Name("SectionTitle".into()));
    let body_font = FontId::proportional(12.5);
    let keycap_font = FontId::proportional(11.5);

    let (title_galley, keycap_galleys, body_galley, box_size) = ctx.fonts_mut(|fonts| {
        let title_galley = if title.is_empty() {
            None
        } else {
            Some(fonts.layout_no_wrap(title.to_owned(), title_font, TEXT_COLOR))
        };
        let keycap_galleys: Vec<_> = caps
            .into_iter()
            .map(|cap| fonts.layout_no_wrap(cap, keycap_font.clone(), TEXT_COLOR))
            .collect();

        let keycaps_width = keycaps_total_width(&keycap_galleys);
        let title_row_width = title_galley.as_ref().map_or(0.0, |g| g.size().x)
            + if title_galley.is_some() && keycaps_width > 0.0 {
                TITLE_KEYCAP_GAP
            } else {
                0.0
            }
            + keycaps_width;

        let natural_body_w = if body.is_empty() {
            0.0
        } else {
            fonts
                .layout_no_wrap(body.to_owned(), body_font.clone(), TEXT_COLOR)
                .size()
                .x
                .min(MAX_CONTENT_WIDTH)
        };
        let wrap_width = natural_body_w.max(title_row_width).clamp(80.0, MAX_CONTENT_WIDTH);

        let body_galley = if body.is_empty() {
            None
        } else {
            Some(fonts.layout(body.to_owned(), body_font, TEXT_COLOR, wrap_width))
        };

        let content_width = title_row_width
            .max(body_galley.as_ref().map_or(0.0, |g| g.size().x))
            .max(1.0);
        let title_row_h = match (&title_galley, keycap_galleys.is_empty()) {
            (Some(t), false) => t.size().y.max(KEYCAP_H),
            (Some(t), true) => t.size().y,
            (None, false) => KEYCAP_H,
            (None, true) => 0.0,
        };
        let body_h = body_galley.as_ref().map_or(0.0, |g| g.size().y);
        let middle_gap = if title_row_h > 0.0 && body_h > 0.0 {
            TITLE_BODY_GAP
        } else {
            0.0
        };
        let box_w = PAD_X * 2.0 + content_width;
        let box_h = PAD_TOP + title_row_h + middle_gap + body_h + PAD_BOTTOM;
        (title_galley, keycap_galleys, body_galley, vec2(box_w, box_h))
    });

    let screen = ctx.content_rect();
    let (box_rect, arrow_edge, arrow_anchor) = place_box(screen, candidate.rect, box_size);

    Area::new(Id::new("control-hint-callout-overlay"))
        .order(Order::Tooltip)
        .interactable(false)
        .movable(false)
        .fixed_pos(box_rect.min)
        .show(ctx, |ui| {
            let painter = ui.painter().with_clip_rect(screen);
            paint_bubble_shape(&painter, box_rect, arrow_edge, arrow_anchor);

            let content_left = box_rect.left() + PAD_X;
            let content_right = box_rect.right() - PAD_X;
            let mut y = box_rect.top() + PAD_TOP;

            let title_row_h = match (&title_galley, keycap_galleys.is_empty()) {
                (Some(t), false) => t.size().y.max(KEYCAP_H),
                (Some(t), true) => t.size().y,
                (None, false) => KEYCAP_H,
                (None, true) => 0.0,
            };

            if let Some(galley) = title_galley {
                let text_y = y + (title_row_h - galley.size().y) * 0.5;
                painter.galley(pos2(content_left, text_y), galley, TEXT_COLOR);
            }

            if !keycap_galleys.is_empty() {
                let mut x = content_right;
                let cap_y = y + (title_row_h - KEYCAP_H) * 0.5;
                for galley in keycap_galleys.into_iter().rev() {
                    let cap_w = (galley.size().x + KEYCAP_PAD_X * 2.0).max(KEYCAP_MIN_W);
                    x -= cap_w;
                    let cap_rect = Rect::from_min_size(pos2(x, cap_y), vec2(cap_w, KEYCAP_H));
                    painter.rect_filled(cap_rect, CornerRadius::same(2), BORDER_AND_KEYCAP);
                    let text_pos = pos2(
                        cap_rect.center().x - galley.size().x * 0.5,
                        cap_rect.center().y - galley.size().y * 0.5,
                    );
                    painter.galley(text_pos, galley, TEXT_COLOR);
                    x -= KEYCAP_GAP;
                }
            }

            if title_row_h > 0.0 && body_galley.is_some() {
                y += title_row_h + TITLE_BODY_GAP;
            }
            if let Some(galley) = body_galley {
                painter.galley(pos2(content_left, y), galley, TEXT_COLOR);
            }
        });
}

fn keycaps_total_width(galleys: &[std::sync::Arc<Galley>]) -> f32 {
    if galleys.is_empty() {
        return 0.0;
    }
    let caps: f32 = galleys
        .iter()
        .map(|g| (g.size().x + KEYCAP_PAD_X * 2.0).max(KEYCAP_MIN_W))
        .sum();
    caps + KEYCAP_GAP * (galleys.len().saturating_sub(1) as f32)
}

fn place_box(screen: Rect, target: Rect, size: Vec2) -> (Rect, ArrowEdge, f32) {
    let min_x = screen.left() + EDGE_MARGIN;
    let max_x = (screen.right() - EDGE_MARGIN - size.x).max(min_x);
    let min_y = screen.top() + EDGE_MARGIN;
    let max_y = (screen.bottom() - EDGE_MARGIN - size.y).max(min_y);

    // Tall narrow buttons (such as sidebar rail tabs) read best horizontally to the side.
    let prefer_side = target.width() <= 48.0 && target.height() >= 28.0;
    if prefer_side {
        let space_left = target.left() - (screen.left() + EDGE_MARGIN);
        let space_right = (screen.right() - EDGE_MARGIN) - target.right();
        let needed = size.x + ARROW_DEPTH;
        if space_left >= needed || space_left >= space_right && space_right < needed {
            let x = (target.left() - ARROW_DEPTH - size.x).max(min_x);
            let y = (target.center().y - size.y * 0.5).clamp(min_y, max_y);
            let rect = Rect::from_min_size(pos2(x, y), size);
            let anchor = target
                .center()
                .y
                .clamp(rect.top() + 12.0, rect.bottom() - 12.0);
            return (rect, ArrowEdge::Right, anchor);
        }
        if space_right >= needed {
            let x = (target.right() + ARROW_DEPTH).min(max_x);
            let y = (target.center().y - size.y * 0.5).clamp(min_y, max_y);
            let rect = Rect::from_min_size(pos2(x, y), size);
            let anchor = target
                .center()
                .y
                .clamp(rect.top() + 12.0, rect.bottom() - 12.0);
            return (rect, ArrowEdge::Left, anchor);
        }
    }

    let space_below = (screen.bottom() - EDGE_MARGIN) - target.bottom();
    let space_above = target.top() - (screen.top() + EDGE_MARGIN);
    let needed_y = size.y + ARROW_DEPTH;
    let x = (target.center().x - size.x * 0.5).clamp(min_x, max_x);
    let (y, edge) = if space_below >= needed_y || space_below >= space_above {
        ((target.bottom() + ARROW_DEPTH).min(max_y), ArrowEdge::Top)
    } else {
        ((target.top() - ARROW_DEPTH - size.y).max(min_y), ArrowEdge::Bottom)
    };
    let rect = Rect::from_min_size(pos2(x, y), size);
    let anchor = target
        .center()
        .x
        .clamp(rect.left() + 12.0, rect.right() - 12.0);
    (rect, edge, anchor)
}

fn paint_bubble_shape(painter: &Painter, rect: Rect, edge: ArrowEdge, anchor: f32) {
    let (base_a, tip, base_b) = match edge {
        ArrowEdge::Top => (
            pos2(anchor - ARROW_HALF_BASE, rect.top() + 0.5),
            pos2(anchor, rect.top() - ARROW_DEPTH),
            pos2(anchor + ARROW_HALF_BASE, rect.top() + 0.5),
        ),
        ArrowEdge::Bottom => (
            pos2(anchor - ARROW_HALF_BASE, rect.bottom() - 0.5),
            pos2(anchor, rect.bottom() + ARROW_DEPTH),
            pos2(anchor + ARROW_HALF_BASE, rect.bottom() - 0.5),
        ),
        ArrowEdge::Left => (
            pos2(rect.left() + 0.5, anchor - ARROW_HALF_BASE),
            pos2(rect.left() - ARROW_DEPTH, anchor),
            pos2(rect.left() + 0.5, anchor + ARROW_HALF_BASE),
        ),
        ArrowEdge::Right => (
            pos2(rect.right() - 0.5, anchor - ARROW_HALF_BASE),
            pos2(rect.right() + ARROW_DEPTH, anchor),
            pos2(rect.right() - 0.5, anchor + ARROW_HALF_BASE),
        ),
    };

    painter.rect(
        rect,
        CornerRadius::same(CORNER_RADIUS as u8),
        BUBBLE_FILL,
        Stroke::new(1.0, BORDER_AND_KEYCAP),
        StrokeKind::Outside,
    );
    painter.add(Shape::convex_polygon(
        vec![base_a, tip, base_b],
        BUBBLE_FILL,
        Stroke::NONE,
    ));
    let edge_stroke = Stroke::new(1.0, BORDER_AND_KEYCAP);
    painter.line_segment([base_a, tip], edge_stroke);
    painter.line_segment([tip, base_b], edge_stroke);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_splitting_splits_plus_separated_keys() {
        let ctx = Context::default();
        assert_eq!(shortcut_caps(&ctx, "Alt+1"), vec!["Alt", "1"]);
        assert_eq!(shortcut_caps(&ctx, "Ctrl+B").len(), 2);
        assert_eq!(shortcut_caps(&ctx, "Space"), vec!["Space"]);
        assert!(shortcut_caps(&ctx, "").is_empty());
    }

    #[test]
    fn switching_grace_window_keeps_adjacent_hints_immediate() {
        let mut state = HintState::default();
        let a = Id::new("a");
        let b = Id::new("b");
        assert!(!should_show_immediately(&state, a, 10.0));

        state.visible_id = Some(a);
        assert!(should_show_immediately(&state, b, 10.2));

        hide_active(&mut state, 10.5);
        assert!(should_show_immediately(&state, b, 10.8));
        assert!(!should_show_immediately(&state, b, 11.2));
    }

    #[test]
    fn side_bar_buttons_place_bubble_horizontally() {
        let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 800.0));
        let right_rail_btn = Rect::from_min_size(pos2(1156.0, 140.0), vec2(36.0, 36.0));
        let (rect, edge, _) = place_box(screen, right_rail_btn, vec2(240.0, 80.0));
        assert_eq!(edge, ArrowEdge::Right);
        assert!(rect.right() < right_rail_btn.left());

        let left_rail_btn = Rect::from_min_size(pos2(8.0, 140.0), vec2(36.0, 36.0));
        let (rect, edge, _) = place_box(screen, left_rail_btn, vec2(240.0, 80.0));
        assert_eq!(edge, ArrowEdge::Left);
        assert!(rect.left() > left_rail_btn.right());
    }
}
