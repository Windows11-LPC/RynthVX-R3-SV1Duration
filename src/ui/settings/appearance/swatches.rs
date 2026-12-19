//! Round color swatches, one per theme slot, each opening egui's color picker.

use crate::{
    app::App,
    ui::theme::{BORDER, MUTED, Palette, Slot, TEXT, palette::rgb},
};
use eframe::egui::{color_picker::Alpha, *};

const CELL_WIDTH: f32 = 88.0;
const CELL_HEIGHT: f32 = 82.0;
const RADIUS: f32 = 19.0;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let preset = app.appearance.preset_palette(&app.preferences.theme_preset);
    let modified = preset != Some(app.preferences.theme);
    ui.horizontal(|ui| {
        let name = &app.preferences.theme_preset;
        let status = if preset.is_none() {
            crate::lformat!("Editing “{}” (unsaved)", name)
        } else if modified {
            crate::lformat!("Editing “{}” (modified)", name)
        } else {
            crate::lformat!("Editing “{}”", name)
        };
        ui.label(RichText::new(status).size(11.0).color(MUTED()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(preset) = preset
                && ui
                    .add_enabled(modified, Button::new(crate::i18n::t("Revert")))
                    .on_hover_text(crate::i18n::t("Restore every color from the selected preset."))
                    .clicked()
            {
                app.preferences.theme = preset;
            }
        });
    });
    ui.add_space(6.0);
    let width = ui.available_width();
    let columns = ((width / CELL_WIDTH).floor() as usize).clamp(3, Slot::ALL.len());
    let cell_width = width / columns as f32;
    let rows = Slot::ALL.len().div_ceil(columns);
    let (grid, _) = ui.allocate_exact_size(vec2(width, rows as f32 * CELL_HEIGHT), Sense::hover());
    for (index, slot) in Slot::ALL.into_iter().enumerate() {
        let (row, column) = (index / columns, index % columns);
        let cell = Rect::from_min_size(
            grid.min + vec2(column as f32 * cell_width, row as f32 * CELL_HEIGHT),
            vec2(cell_width, CELL_HEIGHT),
        );
        swatch(ui, cell, slot, &mut app.preferences.theme, preset.unwrap_or(Palette::DEFAULT));
    }
}

fn swatch(ui: &mut Ui, cell: Rect, slot: Slot, palette: &mut Palette, preset: Palette) {
    let center = pos2(cell.center().x, cell.top() + RADIUS + 4.0);
    let circle = Rect::from_center_size(center, Vec2::splat(RADIUS * 2.0));
    let id = ui.id().with(("theme-swatch", slot.label()));
    let response = ui.interact(circle, id, Sense::click());
    let popup_id = id.with("popup");
    let open = Popup::is_id_open(ui.ctx(), popup_id);
    let painter = ui.painter();
    let color = palette.color(slot);
    painter.circle_filled(center + vec2(0.0, 1.5), RADIUS, Color32::from_black_alpha(70));
    painter.circle_filled(center, RADIUS, color);
    let ring = if open || response.hovered() { TEXT() } else { BORDER() };
    painter.circle_stroke(center, RADIUS, Stroke::new(if open { 2.0 } else { 1.0 }, ring));
    label(painter, &two_lines(slot.label()), pos2(cell.center().x, circle.bottom() + 6.0), cell.width() - 6.0, MUTED());
    let response = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(slot.label());
    let parent = ui.layer_id();
    Popup::menu(&response)
        .id(popup_id)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            crate::ui::popup::register_child(ui.ctx(), parent, ui.layer_id());
            ui.spacing_mut().slider_width = 275.0;
            ui.label(RichText::new(slot.label()).color(TEXT()));
            let mut edited = color;
            if color_picker::color_picker_color32(ui, &mut edited, Alpha::Opaque) {
                *palette.slot_mut(slot) = [edited.r(), edited.g(), edited.b()];
            }
            ui.horizontal(|ui| {
                hex_field(ui, id.with("hex"), palette.slot_mut(slot));
                let original = preset.get(slot);
                if ui
                    .add_enabled(palette.get(slot) != original, Button::new(crate::i18n::t("Reset")))
                    .on_hover_text(crate::i18n::t("Restore this color from the selected preset."))
                    .clicked()
                {
                    *palette.slot_mut(slot) = original;
                }
                let (preview, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                ui.painter().rect_filled(preview, 3, rgb(original));
                ui.painter().rect_stroke(preview, 3, Stroke::new(1.0, BORDER()), StrokeKind::Inside);
            });
        });
}

/// `#RRGGBB` entry; the draft lives in temp memory until it parses.
fn hex_field(ui: &mut Ui, id: Id, value: &mut [u8; 3]) {
    let current = format!("#{:02X}{:02X}{:02X}", value[0], value[1], value[2]);
    let mut text = ui.data_mut(|data| data.get_temp::<String>(id)).unwrap_or_else(|| current.clone());
    let response = super::super::widgets::text_field(ui, TextEdit::singleline(&mut text).id(id).desired_width(76.0).char_limit(7).font(TextStyle::Monospace));
    if response.changed() && let Some(parsed) = parse_hex(&text) {
        *value = parsed;
    }
    if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
    } else {
        ui.data_mut(|data| data.remove::<String>(id));
    }
}

fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let channel = |index: usize| u8::from_str_radix(&digits[index..index + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// Puts a bracketed qualifier ("Grid (Light Rows)") or the part after a slash
/// ("Tabs / Menu Bar") on its own second line instead of wrapping mid-phrase.
fn two_lines(label: &str) -> String {
    for open in [" (", "（", "("] {
        if let Some(index) = label.find(open).filter(|&index| index > 0) {
            return format!("{}
{}", label[..index].trim_end(), label[index..].trim_start());
        }
    }
    if let Some(index) = label.find(" / ") {
        return format!("{} /
{}", &label[..index], &label[index + 3..]);
    }
    label.to_owned()
}

/// Centered label under a swatch. Lines wrap only between words; a line still wider
/// than `available` (one long word) is squeezed horizontally at full font size.
fn label(painter: &Painter, text: &str, top_center: Pos2, available: f32, color: Color32) {
    let font = FontId::proportional(11.5);
    let measure = |line: &str| painter.layout_no_wrap(line.to_owned(), font.clone(), color).size().x;
    let mut lines = Vec::new();
    for explicit in text.lines() {
        let mut line = String::new();
        for word in explicit.split_whitespace() {
            let candidate = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if !line.is_empty() && measure(&candidate) > available {
                lines.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = candidate;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    let galleys: Vec<_> = lines.into_iter().map(|line| painter.layout_no_wrap(line, font.clone(), color)).collect();
    // Galley meshes carry texel UVs; normalize them against the font atlas like the tessellator does.
    let [atlas_width, atlas_height] = painter.ctx().fonts(|fonts| fonts.font_image_size());
    let uv_scale = vec2(1.0 / atlas_width as f32, 1.0 / atlas_height as f32);
    let mut y = top_center.y;
    for galley in galleys {
        let size = galley.size();
        let squeeze = (available / size.x.max(1.0)).min(1.0);
        let left = top_center.x - size.x * squeeze * 0.5;
        let mut mesh = Mesh::default();
        for row in &galley.rows {
            let base = mesh.vertices.len() as u32;
            mesh.indices.extend(row.visuals.mesh.indices.iter().map(|index| index + base));
            mesh.vertices.extend(row.visuals.mesh.vertices.iter().map(|vertex| {
                let position = row.pos + vertex.pos.to_vec2();
                epaint::Vertex {
                    pos: pos2(left + position.x * squeeze, y + position.y),
                    uv: pos2(vertex.uv.x * uv_scale.x, vertex.uv.y * uv_scale.y),
                    color: if vertex.color == Color32::PLACEHOLDER { color } else { vertex.color },
                }
            }));
        }
        painter.add(Shape::mesh(mesh));
        y += size.y;
    }
}
