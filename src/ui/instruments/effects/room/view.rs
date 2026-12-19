use crate::{
    app::App,
    ui::{icons::Icon, theme::*, track_color::TrackColors},
};
use eframe::egui::*;
use serde_json::{Value, json};

#[derive(Clone)]
struct Drag {
    original: [f32; 2],
    origin: Pos2,
}

fn coordinates(value: &Value) -> [f32; 2] {
    [
        super::super::number(value, "positionX", 0.0) as f32,
        super::super::number(value, "positionY", 0.0) as f32,
    ]
}

fn position(rect: Rect, size: f32, value: [f32; 2]) -> Pos2 {
    let baseline = (rect.top() + rect.width() * 0.5 - 4.0).min(rect.bottom() - 40.0);
    pos2(
        rect.center().x + value[0] * rect.width() / size,
        baseline - value[1] * rect.width() / size,
    )
}

pub(in crate::ui::instruments::effects) fn show(
    app: &App,
    ui: &mut Ui,
    value: &mut Value,
    linked: &mut bool,
) {
    ui.checkbox(linked, crate::i18n::t("Link settings across all tracks"));
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 148.0), Sense::hover());
    let id = ui.make_persistent_id("room-position");
    let size = super::super::number(value, "size", 15.0) as f32;
    let point = position(rect, size, coordinates(value));
    let response = ui
        .interact(
            Rect::from_center_size(point, Vec2::splat(22.0)).intersect(rect),
            id,
            Sense::drag(),
        )
        .on_hover_cursor(CursorIcon::Grab);
    let mut drag = ui.ctx().data(|data| data.get_temp::<Drag>(id));
    if response.drag_started()
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
    {
        drag = Some(Drag {
            original: coordinates(value),
            origin,
        });
    }
    if (response.dragged() || response.drag_stopped())
        && let Some(drag) = &drag
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let delta = (pointer - drag.origin) * size / rect.width();
        value["positionX"] = json!(
            (((drag.original[0] + delta.x) * 2.0).round() * 0.5).clamp(-size * 0.5, size * 0.5)
        );
        value["positionY"] =
            json!((((drag.original[1] - delta.y) * 2.0).round() * 0.5).clamp(0.0, size * 0.5));
    }
    if response.drag_stopped() || !ui.input(|input| input.pointer.primary_down()) {
        drag = None;
    }
    ui.ctx().data_mut(|data| {
        if let Some(drag) = drag {
            data.insert_temp(id, drag);
        } else {
            data.remove::<Drag>(id);
        }
    });
    if app.preferences.graph_coordinate_entry {
        let current = coordinates(value);
        let hit = response
            .hovered()
            .then_some(((), position(rect, size, current), current.map(f64::from)));
        crate::ui::graph_points::edit(
            ui,
            id.with("coordinates"),
            hit,
            ["X (m)", "Y (m)"],
            true,
            |_, old, [x, y]| {
                let half = f64::from(size) / 2.0;
                if old != current.map(f64::from)
                    || !(-half..=half).contains(&x)
                    || !(0.0..=half).contains(&y)
                {
                    return false;
                }
                if old[0] != x {
                    value["positionX"] = json!(x as f32);
                }
                if old[1] != y {
                    value["positionY"] = json!(y as f32);
                }
                true
            },
        );
    }
    super::super::knobs(
        ui,
        value,
        &[
            (
                "size",
                "Room Size",
                super::super::scale(5.0, 30.0, 15.0, 0.1, false, " m"),
            ),
            (
                "reflectionGain",
                "Reflection",
                super::super::scale(-15.0, 15.0, 0.0, 0.1, false, " dB"),
            ),
        ],
        None,
    );
    paint(app, ui, rect, value);
}

fn paint(app: &App, ui: &Ui, rect: Rect, value: &Value) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect(
        rect,
        4,
        CANVAS(),
        Stroke::new(0.5, BORDER()),
        StrokeKind::Inside,
    );
    if !ui.is_enabled() {
        return;
    }
    let size = super::super::number(value, "size", 15.0) as f32;
    let baseline = position(rect, size, [0.0, 0.0]).y;
    let area = Rect::from_min_max(
        rect.min + vec2(1.0, 1.0),
        pos2(rect.right() - 1.0, baseline),
    );
    let grid = painter.with_clip_rect(area.intersect(ui.clip_rect()));
    for index in -(size.ceil() as i32)..=(size.ceil() as i32) {
        let x = position(rect, size, [index as f32, 0.0]).x;
        grid.vline(x, area.y_range(), Stroke::new(0.5, BORDER()));
        if index >= 0 {
            let y = position(rect, size, [0.0, index as f32]).y;
            grid.hline(area.x_range(), y, Stroke::new(0.5, BORDER()));
        }
    }
    painter.hline(area.x_range(), baseline, Stroke::new(1.0, MUTED()));
    for offset in [-16.0, 16.0] {
        Icon::DynamicMicrophone.paint(
            ui,
            Rect::from_center_size(
                pos2(rect.center().x + offset, baseline + 20.0),
                vec2(25.0, 26.0),
            ),
            MUTED(),
        );
    }
    for track in app
        .editor
        .project
        .tracks
        .iter()
        .filter(|track| !track.is_instrument() && !track.is_instrumental())
    {
        let selected = track.id == app.editor.track;
        let room = if selected {
            value
        } else {
            track
                .mixer
                .get("fxParams")
                .and_then(|fx| fx.get("room"))
                .unwrap_or(&Value::Null)
        };
        if !selected && room.get("enabled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let point = position(rect, size, coordinates(room)).clamp(area.min, area.max);
        let color = TrackColors::new(track).accent;
        painter.circle_filled(
            point,
            if selected { 6.0 } else { 4.0 },
            if selected {
                color
            } else {
                color.gamma_multiply(0.6)
            },
        );
        if selected {
            painter.circle_stroke(point, 8.0, Stroke::new(1.0, color));
        }
    }
    // Truncate room dimensions while keeping knob formatting at one decimal.
    painter.text(
        rect.right_bottom() - vec2(8.0, 16.0),
        Align2::RIGHT_CENTER,
        format!("{0}x{0}m", size as i32),
        FontId::proportional(10.0),
        MUTED(),
    );
}
