use crate::{
    app::App,
    ui::{
        child,
        state::{Column, ToolRailDock},
        theme::*,
    },
};
use eframe::egui::*;

/// Space between the docked rail and the cards beside it.
pub const GAP: f32 = 5.0;

#[derive(Clone, Copy)]
struct RailDrag {
    offset: Vec2,
}

/// A place between two cards the rail can snap into: the column on its left and the gap's
/// horizontal centre.
pub struct Slot {
    pub after: Column,
    pub center: f32,
}

fn floating_size(app: &App, workspace: Rect) -> Vec2 {
    let buttons: f32 = if app.editor.current_track().is_instrument() {
        8.0
    } else {
        9.0
    };
    vec2(
        super::WIDTH,
        (buttons * 48.0 + 64.0).min(workspace.height()),
    )
}

fn constrain(origin: Pos2, size: Vec2, workspace: Rect) -> Pos2 {
    pos2(
        origin.x.clamp(
            workspace.left(),
            (workspace.right() - size.x).max(workspace.left()),
        ),
        origin.y.clamp(
            workspace.top(),
            (workspace.bottom() - size.y).max(workspace.top()),
        ),
    )
}

/// The dock in effect for the displayed `columns`. A rail docked after a column that is hidden
/// or last on screen sits at the right edge.
pub fn resolve(dock: ToolRailDock, columns: &[Column]) -> ToolRailDock {
    match dock {
        ToolRailDock::After(column)
            if !columns[..columns.len().saturating_sub(1)].contains(&column) =>
        {
            ToolRailDock::Right
        }
        dock => dock,
    }
}

/// The workspace left for the cards once a docked rail takes its width. A rail between cards
/// takes its width from the right; the card layout inserts it after its column.
pub fn cards_area(app: &App, workspace: Rect) -> Rect {
    let reserved = super::WIDTH + GAP;
    match app.view.tool_rail_dock {
        ToolRailDock::Left => Rect::from_min_max(workspace.min + vec2(reserved, 0.0), workspace.max),
        ToolRailDock::Right | ToolRailDock::After(_) => {
            Rect::from_min_max(workspace.min, workspace.max - vec2(reserved, 0.0))
        }
        ToolRailDock::Floating => workspace,
    }
}

fn edge(workspace: Rect, dock: ToolRailDock) -> Rect {
    let x = match dock {
        ToolRailDock::Left => workspace.left(),
        _ => workspace.right() - super::WIDTH,
    };
    Rect::from_min_size(pos2(x, workspace.top()), vec2(super::WIDTH, workspace.height()))
}

/// The dock the pointer at `x` snaps to, with the rect it would take, or floating.
fn snap_target(x: f32, workspace: Rect, slots: &[Slot]) -> (ToolRailDock, Option<Rect>) {
    let edges = [
        (ToolRailDock::Left, workspace.left() + super::WIDTH / 2.0),
        (ToolRailDock::Right, workspace.right() - super::WIDTH / 2.0),
    ];
    let candidates = edges.into_iter().chain(
        slots
            .iter()
            .map(|slot| (ToolRailDock::After(slot.after), slot.center)),
    );
    let nearest = candidates
        .map(|(dock, center)| (dock, center, (x - center).abs()))
        .filter(|(_, _, distance)| *distance <= super::WIDTH)
        .min_by(|a, b| a.2.total_cmp(&b.2));
    match nearest {
        Some((dock @ ToolRailDock::After(_), center, _)) => (
            dock,
            Some(Rect::from_center_size(
                pos2(center, workspace.center().y),
                vec2(super::WIDTH, workspace.height()),
            )),
        ),
        Some((dock, _, _)) => (dock, Some(edge(workspace, dock))),
        None => (ToolRailDock::Floating, None),
    }
}

/// Shows the rail, either in `docked` or floating over `workspace`, and handles dragging it to a
/// workspace edge, into one of the `slots` between cards, or anywhere else to float.
pub fn show(app: &mut App, ui: &mut Ui, workspace: Rect, docked: Option<Rect>, slots: &[Slot]) {
    let id = Id::new("tool-rail-docking-drag");
    if !ui.input(|input| {
        input.pointer.primary_down() || input.pointer.button_released(PointerButton::Primary)
    }) {
        ui.ctx().data_mut(|data| data.remove::<RailDrag>(id));
    }
    let drag = ui.ctx().data(|data| data.get_temp::<RailDrag>(id));
    let size = floating_size(app, workspace);
    let travel = (workspace.size() - size).max(Vec2::ZERO);
    let saved = Rect::from_min_size(
        workspace.min + travel * Vec2::from(app.view.tool_rail_position),
        size,
    );
    let resting = docked.unwrap_or(saved);
    let floating = drag.is_some() || docked.is_none();
    let origin = drag
        .and_then(|drag| {
            ui.input(|input| input.pointer.interact_pos())
                .map(|pointer| pointer - drag.offset)
        })
        .unwrap_or(resting.min);
    let rect = if floating {
        Rect::from_min_size(constrain(origin, size, workspace), size)
    } else {
        resting
    };
    let response = if floating {
        Area::new(Id::new("floating-action-bar"))
            .order(Order::Middle)
            .fixed_pos(rect.min)
            .movable(false)
            .constrain_to(workspace)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_max_size(rect.size());
                super::show(app, &mut child(ui, rect, "tool-rail"))
            })
            .inner
    } else {
        super::show(app, &mut child(ui, rect, "tool-rail"))
    };
    if response.drag_started()
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
    {
        let offset =
            (origin - rect.min).clamp(Vec2::ZERO, (size - Vec2::splat(4.0)).max(Vec2::ZERO));
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, RailDrag { offset }));
    }
    if response.dragged() || response.drag_stopped() {
        let pointer = response.interact_pointer_pos().unwrap_or(rect.center());
        let (target, preview) = snap_target(pointer.x, workspace, slots);
        if let Some(preview) = preview {
            let painter = ui.painter();
            painter.rect_filled(preview, 3, accent(ui).gamma_multiply(0.20));
            painter.rect_stroke(preview, 3, Stroke::new(1.0, accent(ui)), StrokeKind::Inside);
        }
        if response.drag_stopped() {
            app.view.tool_rail_dock = target;
            for axis in 0..2 {
                app.view.tool_rail_position[axis] = if travel[axis] > 0.0 {
                    ((rect.min[axis] - workspace.min[axis]) / travel[axis]).clamp(0.0, 1.0)
                } else {
                    0.0
                };
            }
            ui.ctx().data_mut(|data| data.remove::<RailDrag>(id));
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        ui.ctx().request_repaint();
    }
}

/// The rail's rect when docked at a workspace edge.
pub fn edge_rect(workspace: Rect, dock: ToolRailDock) -> Option<Rect> {
    match dock {
        ToolRailDock::Left | ToolRailDock::Right => Some(edge(workspace, dock)),
        _ => None,
    }
}
