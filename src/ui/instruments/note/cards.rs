use crate::ui::theme::*;
use eframe::egui::*;

pub(super) fn show(ui: &mut Ui, labels: [(&str, &'static [u8]); 3]) -> Option<usize> {
    // Grid card metrics: three columns, four-pixel gaps, 56-pixel rows.
    let width = ((ui.available_width() - 8.0) / 3.0).max(1.0);
    let label_size = 11.0;
    let widest_label = labels
        .iter()
        .map(|(key, _)| {
            ui.painter()
                .layout_no_wrap(
                    crate::i18n::t(key).to_owned(),
                    FontId::proportional(label_size),
                    TEXT(),
                )
                .size()
                .x
        })
        .fold(1.0, f32::max);
    // Use one compact font across the row, including longer translated labels.
    let label_font =
        FontId::proportional(label_size * ((width - 8.0).max(1.0) / widest_label).min(1.0));
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (index, (key, svg)) in labels.into_iter().enumerate() {
            let text = crate::i18n::t(key);
            let (rect, response) = ui.allocate_exact_size(vec2(width, 56.0), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
            ui.painter().rect_filled(
                rect,
                3,
                if response.hovered() && ui.is_enabled() {
                    BUTTON_HOVER()
                } else {
                    BORDER()
                },
            );
            let mut clipped = ui.new_child(UiBuilder::new().max_rect(rect));
            clipped.set_clip_rect(rect.intersect(ui.clip_rect()));
            Image::from_bytes(format!("bytes://rinstx-retake-{key}.svg"), svg)
                .tint(accent(ui).gamma_multiply(if ui.is_enabled() { 0.3 } else { 0.15 }))
                .fit_to_exact_size(rect.size())
                .paint_at(&clipped, rect);
            let color = if ui.is_enabled() { TEXT() } else { MUTED() };
            let galley = ui
                .painter()
                .layout_no_wrap(text.to_owned(), label_font.clone(), color);
            clipped
                .painter()
                .galley(rect.center() - galley.size() * 0.5, galley, color);
            if response.clicked() {
                clicked = Some(index);
            }
        }
    });
    clicked
}
