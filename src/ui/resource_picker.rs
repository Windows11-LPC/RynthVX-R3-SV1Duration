use crate::ui::{icons::Icon, theme::*};
use eframe::egui::*;
pub fn height(ctx: &Context) -> f32 {
    (ctx.content_rect().height() - 28.0).clamp(48.0, 1000.0)
}
pub fn frame(ctx: &Context) -> Frame {
    Frame::popup(&ctx.style_of(Theme::Dark))
        .fill(crate::ui::theme::SURFACE())
        .stroke(Stroke::new(0.8, BUTTON_ACTIVE()))
        .corner_radius(5)
        .inner_margin(4)
}
pub(crate) fn selection_card(
    ui: &mut Ui,
    name: &str,
    hint: Option<&str>,
    hint_tag: Option<&str>,
    tooltip: Option<String>,
    label: &str,
    artwork: impl FnOnce(&Ui, Rect),
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
    ui.painter().rect(
        rect,
        4,
        if response.hovered() { BUTTON() } else { BORDER() },
        Stroke::new(0.7, BUTTON()),
        StrokeKind::Inside,
    );
    let art = Rect::from_min_size(rect.min, Vec2::splat(60.0));
    artwork(ui, art);
    let label_rect = Rect::from_min_max(
        pos2(art.right() + 8.0, rect.top()),
        rect.max - vec2(26.0, 0.0),
    );
    let painter = ui
        .painter()
        .with_clip_rect(label_rect.intersect(ui.clip_rect()));
    painter.text(
        label_rect.left_center() - vec2(0.0, if hint.is_some() { 9.0 } else { 0.0 }),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(13.0),
        TEXT(),
    );
    if let Some(hint) = hint {
        let hint = painter.text(
            label_rect.left_center() + vec2(0.0, 12.0),
            Align2::LEFT_CENTER,
            hint,
            FontId::proportional(10.5),
            MUTED(),
        );
        if let Some(text) = hint_tag {
            tag(&painter, pos2(hint.right() + 6.0, hint.center().y), text);
        }
    }
    Icon::ChevronDown.paint(
        ui,
        Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), Vec2::splat(12.0)),
        MUTED(),
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    let response = if let Some(tooltip) = tooltip {
        response.on_hover_text(tooltip)
    } else {
        response
    };
    response.on_hover_cursor(CursorIcon::Default)
}

/// Small text pill whose left edge sits at `left_center`; returns its rect.
pub(crate) fn tag(painter: &Painter, left_center: Pos2, text: &str) -> Rect {
    let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(10.0), TEXT());
    let rect = Rect::from_min_size(
        left_center - vec2(0.0, 8.0),
        vec2(galley.size().x + 8.0, 16.0),
    );
    painter.rect_filled(rect, 2, BUTTON_ACTIVE());
    painter.galley(rect.left_center() + vec2(4.0, -galley.size().y / 2.0), galley, TEXT());
    rect
}

pub fn card(ui: &mut Ui, selected: bool, enabled: bool, compact: bool) -> (Response, Rect, Rect) {
    // Standard/compact card sizes: 76/40 px rows with 64/32 px artwork.
    let height = if compact { 40.0 } else { 76.0 };
    let artwork_size = if compact { 32.0 } else { 64.0 };
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if selected || (enabled && response.hovered()) {
        ui.painter()
            .rect_filled(rect, 5, if selected { BUTTON_HOVER() } else { BUTTON() });
    }
    let art = Rect::from_min_size(
        rect.min + vec2(12.0, (height - artwork_size) * 0.5),
        Vec2::splat(artwork_size),
    );
    let content = Rect::from_min_max(
        pos2(art.right() + 12.0, rect.top() + if compact { 0.0 } else { 7.0 }),
        rect.max - vec2(12.0, if compact { 0.0 } else { 4.0 }),
    );
    (response, art, content)
}
pub fn header(ui: &mut Ui, title: &str, compact: &mut bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    ui.painter().text(
        rect.left_center() + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        section_title_font(),
        TEXT(),
    );
    let button_rect = Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), Vec2::splat(28.0));
    let mut button_ui = ui.new_child(UiBuilder::new().max_rect(button_rect));
    let icon = if *compact { Icon::ViewDetailed } else { Icon::ViewCompact };
    let label = crate::i18n::t(if *compact { "Detailed View" } else { "Compact View" });
    let response = button_ui.add(crate::ui::icons::IconButton::new(icon, label)
        .size(button_rect.size()).icon_size(15.5).selected(*compact));
    if response.clicked() {
        *compact = !*compact;
        ui.ctx().request_repaint();
    }
    *compact
}

pub fn menu_row(ui: &mut Ui, label: &str, icon: Option<Icon>, enabled: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 32.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, 3, BUTTON_HOVER());
    }
    let mut x = rect.left() + 8.0;
    if let Some(icon) = icon {
        icon.paint(
            ui,
            Rect::from_center_size(pos2(x + 10.0, rect.center().y), Vec2::splat(20.0)),
            TEXT(),
        );
        x += 28.0;
    }
    ui.painter().text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if enabled { TEXT() } else { MUTED() },
    );
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    response.on_hover_cursor(CursorIcon::Default)
}

pub fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, BUTTON_ACTIVE()),
    );
}
