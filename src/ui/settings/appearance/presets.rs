//! The preset grid: built-in themes followed by the user's saved themes.

use super::preview;
use crate::{
    app::App,
    ui::theme::{BORDER, BUTTON_HOVER, MUTED, Palette, TEXT, accent, library},
};
use eframe::egui::*;
use std::path::PathBuf;

const GAP: f32 = 12.0;
const LABEL_HEIGHT: f32 = 24.0;
const MIN_CARD_WIDTH: f32 = 150.0;
const VISIBLE_ROWS: f32 = 2.35;
const INSET: f32 = 4.0;

enum Action {
    Apply { name: String, palette: Palette, custom: bool },
    Export(PathBuf),
    Delete(PathBuf),
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let layout = |width: f32| {
        let columns = ((width + GAP) / (MIN_CARD_WIDTH + GAP)).floor().clamp(2.0, 4.0) as usize;
        let card_width = (width - GAP * (columns - 1) as f32) / columns as f32;
        (columns, card_width, card_width * 9.0 / 16.0 + LABEL_HEIGHT)
    };
    let (_, _, max_card_height) = layout(ui.available_width());
    let count = library::builtins().len() + app.appearance.custom.len();
    let selected = app.preferences.theme_preset.clone();
    let mut action = None;
    let scroll = ScrollArea::vertical()
        .id_salt("theme-presets")
        .max_height(max_card_height * VISIBLE_ROWS + GAP * 2.0)
        .show(ui, |ui| {
            // Inset so selection borders and hover plates are not clipped by the scroll area.
            let width = ui.available_width() - INSET * 2.0;
            let (columns, card_width, card_height) = layout(width);
            let rows = count.div_ceil(columns);
            let grid_height = rows as f32 * card_height + rows.saturating_sub(1) as f32 * GAP;
            let (grid, _) = ui.allocate_exact_size(vec2(width, grid_height) + Vec2::splat(INSET * 2.0), Sense::hover());
            let grid = grid.shrink(INSET);
            let cell = |index: usize| {
                let (row, column) = (index / columns, index % columns);
                Rect::from_min_size(
                    grid.min + vec2(column as f32 * (card_width + GAP), row as f32 * (card_height + GAP)),
                    vec2(card_width, card_height),
                )
            };
            for (index, (builtin, shot)) in library::builtins().iter().zip(&mut app.appearance.previews).enumerate() {
                let key = format!("theme-preview-{}", builtin.name);
                let thumbnail = match texture(ui.ctx(), &key, builtin.thumbnail.as_deref(), &mut shot.texture, &mut shot.texture_failed) {
                    Some(texture) => Thumbnail::Image(texture),
                    None => Thumbnail::Painted(builtin.palette),
                };
                let response = card(ui, cell(index), &builtin.name, &selected, thumbnail);
                if response.clicked() {
                    action = Some(Action::Apply { name: builtin.name.clone(), palette: builtin.palette, custom: false });
                }
                response.on_hover_text(crate::i18n::t("Built-in Theme"));
            }
            for (offset, entry) in app.appearance.custom.iter_mut().enumerate() {
                let key = format!("theme-thumbnail-{}", entry.custom.path.display());
                let png = entry.custom.theme.thumbnail.as_deref();
                let thumbnail = match texture(ui.ctx(), &key, png, &mut entry.texture, &mut entry.texture_failed) {
                    Some(texture) => Thumbnail::Image(texture),
                    None => Thumbnail::Painted(entry.custom.theme.palette),
                };
                let theme = &entry.custom.theme;
                let response = card(ui, cell(library::builtins().len() + offset), &theme.name, &selected, thumbnail);
                if response.clicked() {
                    action = Some(Action::Apply { name: theme.name.clone(), palette: theme.palette, custom: true });
                }
                let path = entry.custom.path.clone();
                response.on_hover_text(path.display().to_string()).context_menu(|ui| {
                    if ui.button(crate::i18n::t("Export…")).clicked() {
                        action = Some(Action::Export(path.clone()));
                    }
                    if ui.button(crate::i18n::t("Delete Theme")).clicked() {
                        action = Some(Action::Delete(path.clone()));
                    }
                });
            }
        });
    // At the grid's top or bottom edge the leftover wheel delta would scroll the settings page.
    if ui.rect_contains_pointer(scroll.inner_rect) {
        ui.input_mut(|input| input.smooth_scroll_delta.y = 0.0);
    }
    match action {
        Some(Action::Apply { name, palette, custom }) => super::apply_preset(app, &name, palette, custom),
        Some(Action::Export(path)) => super::export_theme(app, &path),
        Some(Action::Delete(path)) => super::delete(app, &path),
        None => {}
    }
}

enum Thumbnail {
    Painted(Palette),
    Image(TextureId),
}

fn card(ui: &mut Ui, rect: Rect, name: &str, selected: &str, thumbnail: Thumbnail) -> Response {
    let response = ui.interact(rect, ui.id().with(("theme-card", name)), Sense::click());
    let is_selected = name.eq_ignore_ascii_case(selected);
    let image = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - LABEL_HEIGHT));
    let painter = ui.painter();
    if response.hovered() && !is_selected {
        painter.rect_filled(rect.expand(4.0), 4, BUTTON_HOVER().gamma_multiply(0.6));
    }
    match thumbnail {
        Thumbnail::Painted(palette) => preview::paint(painter, image, palette),
        Thumbnail::Image(texture) => {
            painter.image(texture, image, cover_uv(ui.ctx(), texture, image), Color32::WHITE);
        }
    }
    let border = if is_selected {
        Stroke::new(2.0, accent(ui))
    } else {
        Stroke::new(1.0, if response.hovered() { MUTED() } else { BORDER() })
    };
    painter.rect_stroke(image, 2, border, StrokeKind::Outside);
    let label = Rect::from_min_max(pos2(rect.left(), image.bottom()), rect.max);
    let galley = painter.layout(
        name.to_owned(),
        FontId::proportional(12.5),
        if is_selected { TEXT() } else { MUTED() },
        label.width(),
    );
    painter.galley(
        pos2(label.center().x - galley.size().x * 0.5, label.center().y - galley.size().y * 0.5 + 2.0),
        galley,
        TEXT(),
    );
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, is_selected, name));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// UV rectangle that fills `target` with the texture's center, cropping the excess.
fn cover_uv(ctx: &Context, texture: TextureId, target: Rect) -> Rect {
    let size = ctx.tex_manager().read().meta(texture).map(|meta| meta.size);
    let Some([width, height]) = size else {
        return Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    };
    let source = width as f32 / height.max(1) as f32;
    let wanted = target.aspect_ratio();
    if source > wanted {
        let span = wanted / source;
        Rect::from_min_max(pos2(0.5 - span * 0.5, 0.0), pos2(0.5 + span * 0.5, 1.0))
    } else {
        let span = source / wanted;
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, span))
    }
}

fn texture(
    ctx: &Context,
    key: &str,
    png: Option<&[u8]>,
    texture: &mut Option<TextureHandle>,
    failed: &mut bool,
) -> Option<TextureId> {
    if texture.is_none() && !*failed {
        let decoded = png.and_then(|png| image::load_from_memory_with_format(png, image::ImageFormat::Png).ok());
        match decoded {
            Some(decoded) => {
                let rgba = decoded.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let image = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                *texture = Some(ctx.load_texture(key, image, TextureOptions::LINEAR));
            }
            None => *failed = png.is_some(),
        }
    }
    texture.as_ref().map(TextureHandle::id)
}
