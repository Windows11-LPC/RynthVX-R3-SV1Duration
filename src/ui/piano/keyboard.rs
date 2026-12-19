mod decoration;
mod layout;

use crate::{app::App, ui::track_color::TrackColors};
use eframe::egui::*;
use layout::KeyboardLayout;
pub(super) use layout::white_index;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum KeyLabels {
    None,
    AllNotes,
    #[default]
    RootNotes,
}

impl KeyLabels {
    pub const ALL: [Self; 3] = [Self::None, Self::AllNotes, Self::RootNotes];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::AllNotes => "All notes",
            Self::RootNotes => "Root notes",
        }
    }
}

#[derive(Clone, Copy, Default)]
struct KeyLabelsCard {
    open: bool,
    anchor: Pos2,
}

fn card_id() -> Id {
    Id::new("piano-key-labels-card")
}

fn card_is_open(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<KeyLabelsCard>(card_id()))
        .is_some_and(|card| card.open)
}

#[derive(Default)]
pub struct KeyboardAudition {
    captured: bool,
    note: Option<u8>,
    visible: bool,
}

pub fn begin_keyboard_frame(app: &mut App, ctx: &Context) {
    app.piano_audition.visible = false;
    if blocked(app, ctx) || ctx.input(|i| !i.focused) {
        cancel_audition(app);
    }
}

pub fn end_keyboard_frame(app: &mut App, ctx: &Context) {
    if !app.piano_audition.visible
        || blocked(app, ctx)
        || ctx.input(|i| {
            !i.focused || !i.pointer.has_pointer() || !i.pointer.button_down(PointerButton::Primary)
        })
    {
        let was_active = app.piano_audition.note.is_some();
        cancel_audition(app);
        if was_active {
            ctx.request_repaint();
        }
    }
}

pub fn cancel_audition(app: &mut App) {
    app.piano_audition.captured = false;
    set_note(app, None);
}

pub(super) fn set_note(app: &mut App, note: Option<u8>) {
    if app.piano_audition.note != note {
        app.piano_audition.note = note;
        app.synthesis.audition_key(note);
    }
}

fn modal_open(app: &App) -> bool {
    app.piano_collapsed
        || app.pending.is_some()
        || app.error.is_some()
        || app.settings
        || app.voice_manager
        || app.about
        || app.rename.is_some()
        || app.time_edit.is_some()
        || app.fill_lyrics.is_some()
        || app.modify_dialog.is_some()
        || app.midi_import.is_some()
        || app.synthesis.context_import.dialog.is_some()
        || app.view_pan.is_active()
}

fn blocked(app: &App, ctx: &Context) -> bool {
    modal_open(app) || Popup::is_any_open(ctx) || card_is_open(ctx)
}

pub(super) fn show(app: &mut App, ui: &mut Ui, all: Rect, canvas: Rect) {
    app.piano_audition.visible = true;
    let layout = KeyboardLayout::new(all, canvas, app.view.top_pitch, app.view.row_height);
    let visible = layout.rect.intersect(ui.clip_rect());
    let response = ui.interact(
        visible,
        Id::new("piano-audition-keys"),
        Sense::click_and_drag(),
    );
    let (pressed, held, pointer, focused) = ui.input(|i| {
        (
            i.pointer.button_pressed(PointerButton::Primary),
            i.pointer.button_down(PointerButton::Primary),
            i.pointer.interact_pos(),
            i.focused,
        )
    });
    let mut just_opened_card = false;
    if ui.is_enabled()
        && focused
        && !modal_open(app)
        && !Popup::is_any_open(ui.ctx())
        && response.secondary_clicked()
    {
        let anchor_y = response
            .interact_pointer_pos()
            .map_or(visible.center().y, |point| point.y);
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                card_id(),
                KeyLabelsCard {
                    open: true,
                    anchor: pos2(layout.rect.right() + 6.0, anchor_y - 16.0),
                },
            );
        });
        cancel_audition(app);
        just_opened_card = true;
    }
    let enabled = ui.is_enabled() && focused && !blocked(app, ui.ctx());
    let note = pointer
        .filter(|&point| visible.contains(point))
        .and_then(|point| layout.hit(point));
    if enabled && pressed && response.contains_pointer() && note.is_some() {
        app.piano_audition.captured = true;

        set_note(app, note);
    }
    if app.piano_audition.captured {
        if !enabled || !held {
            cancel_audition(app);
        } else {

            set_note(app, note);
        }
    }
    let accent = TrackColors::new(app.editor.current_track()).accent;
    layout.draw(
        ui,
        audition_notes(app),
        super::scale_guide::effective(app),
        accent,
        app.view.key_labels,
    );
    show_key_labels_card(app, ui, visible, accent, focused, just_opened_card);
    if enabled && note.is_some() {
        response
            .on_hover_cursor(CursorIcon::PointingHand);
    }
}

pub(super) fn audition_notes(app: &App) -> [u64; 2] {
    let mut notes = app.synthesis.midi_notes();
    if let Some(note) = app.piano_audition.note {
        notes[usize::from(note / 64)] |= 1_u64 << (note % 64);
    }
    notes
}

pub(super) fn is_auditioned(notes: [u64; 2], pitch: i32) -> bool {
    (0..=127).contains(&pitch) && notes[pitch as usize / 64] & (1_u64 << (pitch % 64)) != 0
}

pub(super) fn key_labels_rows(app: &mut App, ui: &mut Ui, accent: Color32) -> bool {
    let mut changed = false;
    for mode in KeyLabels::ALL {
        let selected = app.view.key_labels == mode;
        let (rect, response) = ui.allocate_exact_size(
            vec2(ui.available_width().max(128.0), 26.0),
            Sense::click(),
        );
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, 4.0, crate::ui::theme::BUTTON_HOVER());
        } else if selected {
            ui.painter()
                .rect_filled(rect, 4.0, crate::ui::theme::BUTTON().gamma_multiply(0.55));
        }
        let radio = pos2(rect.left() + 12.0, rect.center().y);
        ui.painter().circle_stroke(
            radio,
            5.5,
            Stroke::new(
                1.2,
                if selected {
                    accent
                } else {
                    crate::ui::theme::MUTED()
                },
            ),
        );
        if selected {
            ui.painter().circle_filled(radio, 2.8, accent);
        }
        ui.painter().text(
            pos2(rect.left() + 25.0, rect.center().y),
            Align2::LEFT_CENTER,
            crate::i18n::t(mode.label()),
            FontId::proportional(12.0),
            crate::ui::theme::TEXT(),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if response.clicked() {
            app.view.key_labels = mode;
            changed = true;
        }
    }
    changed
}

fn show_key_labels_card(
    app: &mut App,
    ui: &mut Ui,
    keyboard_rect: Rect,
    accent: Color32,
    focused: bool,
    just_opened: bool,
) {
    let Some(mut state) = ui.ctx().data(|d| d.get_temp::<KeyLabelsCard>(card_id())) else {
        return;
    };
    let slide = ui
        .ctx()
        .animate_bool_responsive(card_id().with("slide"), state.open);
    if !state.open && slide <= 0.01 {
        ui.ctx().data_mut(|d| d.remove::<KeyLabelsCard>(card_id()));
        return;
    }
    let content = ui.ctx().content_rect();
    let x = (state.anchor.x - (1.0 - slide) * 20.0)
        .clamp(content.left() + 4.0, (content.right() - 160.0).max(content.left() + 4.0));
    let y = state
        .anchor
        .y
        .clamp(content.top() + 8.0, (content.bottom() - 126.0).max(content.top() + 8.0));
    let area = Area::new(card_id().with("area"))
        .order(Order::Foreground)
        .fixed_pos(pos2(x, y))
        .show(ui.ctx(), |ui| {
            ui.multiply_opacity(slide);
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .stroke(Stroke::new(1.0, crate::ui::theme::DIALOG_BORDER()))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(6))
                .shadow(ui.style().visuals.popup_shadow)
                .show(ui, |ui| {
                    ui.set_width(138.0);
                    ui.label(
                        RichText::new(crate::i18n::t("Key Labels"))
                            .size(11.0)
                            .color(crate::ui::theme::MUTED()),
                    );
                    ui.add_space(2.0);
                    ui.separator();
                    key_labels_rows(app, ui, accent)
                })
                .inner
        });
    if area.inner {
        state.open = false;
    } else if !just_opened && state.open {
        let card_rect = area.response.rect;
        let dismiss = ui.ctx().input(|i| {
            i.key_pressed(Key::Escape)
                || !focused
                || i.pointer
                    .interact_pos()
                    .is_some_and(|p| !card_rect.contains(p))
                    && (i.pointer.primary_pressed()
                        || i.pointer.button_pressed(PointerButton::Middle)
                        || (i.pointer.secondary_pressed()
                            && i.pointer
                                .interact_pos()
                                .is_none_or(|p| !keyboard_rect.contains(p))))
        });
        if dismiss {
            state.open = false;
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(card_id(), state));
}
