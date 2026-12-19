//! A bordered box with a slanted title tab on its top-left corner.

use crate::ui::theme::{BORDER, PANEL, SURFACE, TEXT, section_title_font};
use eframe::egui::*;

const TAB_HEIGHT: f32 = 22.0;

pub(super) fn show(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let frame = Frame::new()
        .fill(PANEL())
        .stroke(Stroke::new(1.0, BORDER()))
        .corner_radius(3)
        .inner_margin(Margin { left: 10, right: 10, top: TAB_HEIGHT as i8 + 10, bottom: 10 });
    let rect = frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        })
        .response
        .rect;
    let galley = ui.painter().layout_no_wrap(title.to_owned(), section_title_font(), TEXT());
    let tab = Rect::from_min_size(rect.min, vec2(galley.size().x + 26.0, TAB_HEIGHT));
    let fill = SURFACE();
    ui.painter().add(Shape::convex_polygon(
        vec![
            tab.left_top(),
            pos2(tab.right() - 9.0, tab.top()),
            tab.right_bottom(),
            tab.left_bottom(),
        ],
        fill,
        Stroke::NONE,
    ));
    ui.painter().line_segment(
        [pos2(tab.right() - 9.0, tab.top() + 0.5), tab.right_bottom()],
        Stroke::new(1.0, BORDER()),
    );
    ui.painter().hline(tab.left()..=tab.right(), tab.bottom(), Stroke::new(1.0, BORDER()));
    ui.painter().galley(
        pos2(tab.left() + 9.0, tab.center().y - galley.size().y * 0.5),
        galley,
        TEXT(),
    );
}
