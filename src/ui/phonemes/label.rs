use eframe::egui::*;

pub(super) fn paint(painter: &Painter, cell: Rect, text: &str, color: Color32) {
    // Cap centered label width at 64 px (+2 px overhang) with ellipsis disabled.
    let width = cell.width().min(64.0) + 2.0;
    if cell.width() <= 0.0 || width <= 2.0 {
        return;
    }
    let mut job = text::LayoutJob::simple_singleline(
        text.to_owned(), FontId::proportional(12.0), color,
    );
    job.wrap = text::TextWrapping {
        max_width: width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: None,
    };
    let galley = painter.layout_job(job);
    if galley.size().x > width {
        return;
    }
    let position = cell.center() - galley.size() * 0.5;
    painter.with_clip_rect(cell.expand2(vec2(1.0, 0.0)).intersect(painter.clip_rect()))
        .galley(position, galley, color);
}
