use crate::{
    synthesis::instruments::{
        Entry,
        microphones::{Configuration, split},
        rooms::Pack,
    },
    ui::theme::*,
};
use eframe::egui::*;

pub(super) fn show(
    ui: &mut Ui,
    entry: &Entry,
    config: &mut Configuration,
    pack: Option<&Pack>,
    rect: Rect,
    color: Color32,
    scale: f32,
) {
    let font_scale = scale / 0.75;
    let mut content = crate::ui::child(ui, rect, "microphone-plan");
    let ui = &mut content;
    ui.scope(|ui| {
        let inactive = &mut ui.visuals_mut().widgets.inactive;
        inactive.bg_fill = Color32::TRANSPARENT;
        inactive.weak_bg_fill = Color32::TRANSPARENT;
        inactive.bg_stroke = Stroke::NONE;
        crate::ui::theme::dropdown("instrument-room")
            .width(160. * scale)
            .selected_text(super::super::native_label(&format!(
                "Mic_{}",
                config.room.name
            )))
            .show_ui(ui, |ui| {
                if let Some(pack) = pack {
                    for room in &pack.rooms {
                        ui.selectable_value(
                            &mut config.room.name,
                            room.name.clone(),
                            super::super::native_label(&format!("Mic_{}", room.name)),
                        );
                    }
                } else if let Some(room) = &entry.room {
                    ui.selectable_value(
                        &mut config.room.name,
                        room.clone(),
                        super::super::native_label(&format!("Mic_{room}")),
                    );
                }
            });
    });
    let fit = scale / 0.75;
    let plan = super::layout::Plan::new(
        entry,
        pack.and_then(|pack| pack.room(&config.room.name)),
        rect.size() / fit,
    );
    let to_screen = |point: Pos2| rect.min + point.to_vec2() * fit;
    let mut groups = std::collections::BTreeMap::<&str, Vec<Pos2>>::new();
    for mic in &plan.microphones {
        let (group, _) = split(mic.channels[0]);
        if group != "Close" {
            groups.entry(group).or_default().push(to_screen(mic.point));
        }
    }
    // 113e550 connects the outer microphones, then joins interior mics to its midpoint.
    for points in groups.values_mut() {
        points.sort_by(|left, right| left.x.total_cmp(&right.x));
        if points.len() < 2 {
            continue;
        }
        let left = points[0];
        let right = points[points.len() - 1];
        let stroke = Stroke::new(scale, MUTED().gamma_multiply(0.5));
        ui.painter().line_segment([left, right], stroke);
        let midpoint = left + (right - left) * 0.5;
        for &point in &points[1..points.len() - 1] {
            ui.painter().line_segment([midpoint, point], stroke);
        }
    }
    let center = to_screen(plan.pin) - vec2(0.0, 3.75 * fit);
    let radius = 38.0 * scale;
    let mut pin = vec![center + vec2(0.0, radius + 10.0 * scale)];
    pin.extend((0..=72).map(|i| {
        let angle =
            std::f32::consts::FRAC_PI_2 + 0.18 + (std::f32::consts::TAU - 0.36) * i as f32 / 72.0;
        center + vec2(angle.cos(), angle.sin()) * radius
    }));
    ui.painter()
        .add(Shape::closed_line(pin, Stroke::new(3.0 * scale, color)));
    let abbreviation = if entry.name == "Orchestral Flute 1" {
        "Fl".to_owned()
    } else {
        entry
            .name
            .split_whitespace()
            .filter_map(|word| word.chars().next())
            .take(2)
            .collect::<String>()
    };
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        abbreviation,
        FontId::proportional(12.0 * font_scale),
        color,
    );
    let active = config.mix(&entry.microphones);
    for mic in &plan.microphones {
        let tint = if active
            .iter()
            .any(|value| mic.channels.contains(&value.name.as_str()))
        {
            color
        } else {
            MUTED().gamma_multiply(0.4)
        };
        microphone(
            ui,
            mic.channels[0],
            to_screen(mic.point),
            mic.angle,
            tint,
            fit,
        );
    }
}

fn microphone(ui: &Ui, name: &str, point: Pos2, angle: f32, color: Color32, scale: f32) {
    let image = if split(name).0 == "Decca" {
        Image::new(include_image!(
            "../../../../assets/icons/rinstx/microphone-pencil.svg"
        ))
    } else {
        Image::new(include_image!(
            "../../../../assets/icons/rinstx/microphone-condenser.svg"
        ))
    };
    image.tint(color).rotate(angle, vec2(0.5, 0.5)).paint_at(
        ui,
        Rect::from_center_size(point, super::layout::microphone_size(name) * scale),
    );
}
