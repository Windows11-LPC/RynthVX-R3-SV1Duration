use crate::synthesis::instruments::{Entry, microphones::split, rooms::Room};
use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};

pub(super) const PIN_SIZE: Vec2 = vec2(57.0, 64.5);

pub(super) struct Microphone<'a> {
    pub channels: Vec<&'a str>,
    pub point: Pos2,
    pub angle: f32,
}

pub(super) struct Plan<'a> {
    pub pin: Pos2,
    pub microphones: Vec<Microphone<'a>>,
}

pub(super) fn microphone_size(name: &str) -> Vec2 {
    if split(name).0 == "Decca" {
        vec2(8.0, 32.0)
    } else {
        vec2(12.0, 29.0)
    }
}

impl<'a> Plan<'a> {
    pub fn new(entry: &'a Entry, room: Option<&Room>, size: Vec2) -> Self {
        let positions: Option<Vec<_>> = entry
            .microphones
            .iter()
            .map(|name| {
                let (group, side) = split(name);
                let position = if group == "Close" {
                    entry.close_microphones.get(name).map_or_else(
                        || vec2(if side.ends_with("Back") { 0.7 } else { -0.7 }, 0.0),
                        |mic| vec2(mic.position[0], mic.position[1]),
                    )
                } else {
                    let room = room?;
                    let mic = room.microphones.iter().find(|mic| mic.name == *name)?;
                    let position = mic.responses.first()?.position;
                    vec2(position[0] - room.origin[0], position[1] - room.origin[1])
                };
                Some(pos2(-position.y, -position.x))
            })
            .collect();
        let Some(positions) = positions else {
            return Self::fixed(entry);
        };
        // 113b9b0: fit physical positions, including the instrument at (0, 0),
        // inside the plan's 40px native top/bottom margins. UI units are 75% native.
        let bounds = positions.iter().fold(
            Rect::from_min_max(Pos2::ZERO, Pos2::ZERO),
            |bounds, &point| bounds.union(Rect::from_min_max(point, point)),
        );
        let area = Rect::from_min_max(pos2(0.0, 30.0), pos2(size.x, size.y - 30.0));
        let padding = PIN_SIZE
            .length()
            .max(vec2(8.0, 32.0).length())
            .max(vec2(12.0, 29.0).length());
        let mut spacing: f32 = 75.0;
        for (available, extent) in [
            (area.width(), bounds.width()),
            (area.height(), bounds.height()),
        ] {
            if extent > 0.0 {
                spacing = spacing.min((available - padding).max(0.0) / extent);
            }
        }
        let radii: Vec<_> = std::iter::once(PIN_SIZE.length() * 0.5)
            .chain(
                entry
                    .microphones
                    .iter()
                    .map(|name| microphone_size(name).length() * 0.5),
            )
            .collect();
        let mut points = Vec::new();
        for _ in 0..6 {
            let origin = area.center() - bounds.center().to_vec2() * spacing;
            points = std::iter::once(origin)
                .chain(
                    positions
                        .iter()
                        .map(|point| origin + point.to_vec2() * spacing),
                )
                .collect();
            separate(&mut points, &radii);
            let occupied =
                points
                    .iter()
                    .zip(&radii)
                    .fold(Rect::NOTHING, |bounds, (&point, &radius)| {
                        bounds.union(Rect::from_center_size(point, Vec2::splat(radius * 2.0)))
                    });
            let shift = vec2(
                (area.right() - occupied.right())
                    .min(0.0)
                    .max(area.left() - occupied.left()),
                (area.bottom() - occupied.bottom())
                    .min(0.0)
                    .max(area.top() - occupied.top()),
            );
            for point in &mut points {
                *point += shift;
            }
            if occupied.width() <= area.width() && occupied.height() <= area.height() {
                break;
            }
            spacing *= 0.85;
        }
        let pin = points[0];
        let microphones = entry
            .microphones
            .iter()
            .zip(&points[1..])
            .map(|(name, &point)| {
                let delta = point - pin;
                Microphone {
                    channels: vec![name.as_str()],
                    point,
                    angle: (-delta.x).atan2(delta.y),
                }
            })
            .collect();
        Self { pin, microphones }
    }

    fn fixed(entry: &'a Entry) -> Self {
        // 113ca20 / 113b5b0: native schematic when physical room positions are absent.
        let placements = entry.microphones.iter().filter_map(|name| {
            let (group, side) = split(name);
            let (x, y, angle): (f32, f32, f32) = match (group, side) {
                ("Close", side) if side.ends_with("Back") => (194.0, 60.0, 180.0),
                ("Close", _) => (194.0, 194.0, 0.0),
                ("Decca", "L") => (153.0, 312.0, -15.0),
                ("Decca", "C") => (194.0, 288.0, 0.0),
                ("Decca", "R") => (235.0, 312.0, 15.0),
                ("Wide", "L") => (49.0, 366.0, 15.0),
                ("Wide", "R") => (338.0, 366.0, -15.0),
                ("Ambi", "L") => (168.0, 420.0, 0.0),
                ("Ambi", "R") => (220.0, 420.0, 0.0),
                _ => return None,
            };
            Some(Microphone {
                channels: vec![name.as_str()],
                point: pos2(x * 0.75, y * 0.75),
                angle: angle.to_radians(),
            })
        });
        let mut microphones: Vec<Microphone<'a>> = Vec::new();
        for mic in placements {
            if let Some(existing) = microphones.iter_mut().find(|existing| {
                existing.point == mic.point
                    && split(existing.channels[0]).0 == split(mic.channels[0]).0
            }) {
                existing.channels.extend(mic.channels);
            } else {
                microphones.push(mic);
            }
        }
        Self {
            pin: pos2(194.0 * 0.75, 127.0 * 0.75),
            microphones,
        }
    }
}

fn separate(points: &mut [Pos2], radii: &[f32]) {
    // 113c590: keep the instrument fixed, separate overlapping microphones in
    // pairs, and stop after 32 passes (including coincident multi-mic positions).
    for _ in 0..32 {
        let mut moved = false;
        for left in 0..points.len() {
            for right in left + 1..points.len() {
                let delta = points[right] - points[left];
                let distance = delta.length();
                let required = radii[left] + radii[right];
                if distance >= required - 0.0375 {
                    continue;
                }
                let (direction, distance) = if distance < 0.0075 {
                    (Vec2::X, 0.75)
                } else {
                    (delta / distance, distance)
                };
                let displacement = direction * (required - distance);
                if left == 0 {
                    points[right] += displacement;
                } else {
                    points[left] -= displacement * 0.5;
                    points[right] += displacement * 0.5;
                }
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
}
