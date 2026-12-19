use super::*;

pub(super) fn show(
    app: &mut App,
    ui: &mut Ui,
    toggles: &[(&'static str, crate::ui::icons::Icon, &str)],
) {
    const CELL_HEIGHT: f32 = 48.0;
    const CELL_SPACING: f32 = 3.0;
    let row_step = CELL_HEIGHT + CELL_SPACING;
    let width = ui.available_width();
    let rows = toggles.len().div_ceil(3);
    if rows == 0 {
        return;
    }
    let (area, _) = ui.allocate_exact_size(
        vec2(width, rows as f32 * row_step - CELL_SPACING),
        Sense::hover(),
    );
    for (index, &(name, icon, description)) in toggles.iter().enumerate() {
        let column = index % 3;
        let left = ((width + 3.0) * column as f32 / 3.0).floor();
        let right = ((width + 3.0) * (column + 1) as f32 / 3.0).floor() - 3.0;
        let rect = Rect::from_min_max(
            area.min + vec2(left, (index / 3) as f32 * row_step),
            area.min + vec2(right, (index / 3) as f32 * row_step + CELL_HEIGHT),
        );
        let is_enabled = enabled(app, name);
        let selected = chosen(app, name);
        let response = ui.interact(
            rect,
            ui.id().with(("articulation-grid", name)),
            if is_enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if response.hovered() || selected {
            ui.painter().rect_filled(rect, 4, BUTTON());
        }
        let mut clipped = ui.new_child(UiBuilder::new().max_rect(rect));
        clipped.set_clip_rect(rect.intersect(ui.clip_rect()));
        let opacity = if is_enabled { 1.0 } else { 0.4 };
        icon.paint(
            &clipped,
            Rect::from_center_size(pos2(rect.center().x, rect.top() + 16.0), vec2(20.0, 20.0)),
            accent(ui).gamma_multiply(opacity),
        );
        let color = TEXT().gamma_multiply(opacity);
        let mut job = text::LayoutJob::simple_singleline(
            label(name).to_owned(),
            FontId::proportional(11.0),
            color,
        );
        job.wrap = text::TextWrapping {
            max_width: rect.width().max(1.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let galley = ui.painter().layout_job(job);
        let center = pos2(rect.center().x, rect.bottom() - 12.0);
        clipped
            .painter()
            .galley(center - galley.size() * 0.5, galley, color);
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::Button, is_enabled, selected, label(name))
        });
        if response.clicked() {
            toggle(app, name);
        }
        response.on_hover_text(format!("{}\n{}", label(name), crate::i18n::t(description)));
    }
}
