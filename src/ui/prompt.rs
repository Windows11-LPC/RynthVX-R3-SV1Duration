use super::theme::*;
use eframe::egui::*;

#[derive(Clone, Copy)]
pub enum Choice {
    Cancel,
    Discard,
    Save,
}

pub(crate) fn form_frame() -> Frame {
    Frame::new().fill(crate::ui::theme::SURFACE()).corner_radius(4).inner_margin(24)
}

/// Orange used for the label of a button that deletes or discards.
pub(crate) const DESTRUCTIVE: Color32 = Color32::from_rgb(255, 91, 38);

/// The outer frame shared by every prompt that has an icon rail.
pub(crate) fn prompt_frame() -> Frame {
    Frame::NONE.fill(crate::ui::theme::SURFACE()).corner_radius(4).stroke(Stroke::new(0.5, MUTED()))
}

/// Space a prompt's content keeps from its edges: the icon rail plus padding on
/// the left, with the title centred 35 points from the top.
pub(crate) const PROMPT_MARGIN: Margin = Margin { left: 64, right: 24, top: 25, bottom: 24 };

pub(crate) fn prompt_title_font() -> FontId {
    FontId::new(16.0, FontFamily::Name("SectionTitle".into()))
}

pub(crate) fn prompt_button_font() -> FontId {
    FontId::new(14.0, FontFamily::Name("SectionTitle".into()))
}

/// The question rail down the left edge of a confirmation prompt at `rect`.
pub(crate) fn question_rail(ui: &Ui, rect: Rect) {
    rail(ui, rect, Color32::from_rgb(48, 70, 72), "?", Color32::from_rgb(44, 157, 166));
}

fn rail(ui: &Ui, rect: Rect, fill: Color32, glyph: &str, glyph_color: Color32) {
    let p = ui.painter();
    p.rect_filled(
        Rect::from_min_size(rect.min, vec2(40.0, rect.height())),
        CornerRadius { nw: 4, ne: 0, sw: 4, se: 0 },
        fill,
    );
    p.text(pos2(rect.left() + 20.0, rect.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(29.0), glyph_color);
}

pub(super) fn action_button(
    ui: &mut Ui,
    button: Button<'_>,
    size: Vec2,
    enabled: bool,
    fill: Color32,
) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for (visuals, color) in [
            (&mut widgets.inactive, fill),
            (&mut widgets.hovered, fill.lerp_to_gamma(Color32::WHITE, 0.16)),
            (&mut widgets.active, fill.lerp_to_gamma(Color32::BLACK, 0.16)),
        ] {
            visuals.bg_fill = color;
            visuals.weak_bg_fill = color;
        }
        if !enabled {
            ui.disable();
        }
        ui.add_sized(size, button)
    }).inner
}

pub fn preset_name(ctx:&Context,id:&str,text:&mut String,focus:&mut bool)->Option<bool> {
    let mut answer=None;
    let response=Modal::new(Id::new(id))
        .frame(Frame::new().fill(crate::ui::theme::SURFACE()).corner_radius(4).inner_margin(24))
        .show(ctx,|ui|{
            ui.set_width(340.);ui.spacing_mut().item_spacing.y=12.;
            ui.label(RichText::new(crate::i18n::t("Save to New Preset")).font(section_title_font()));
            ui.label(crate::i18n::t("Preset Name"));
            let input=ui.add_sized(vec2(ui.available_width(),28.),TextEdit::singleline(text));
            if *focus {
                input.request_focus();
                if let Some(mut state)=TextEdit::load_state(ctx,input.id){
                    state.cursor.set_char_range(Some(text::CCursorRange::two(text::CCursor::new(0),text::CCursor::new(text.chars().count()))));
                    state.store(ctx,input.id);
                }
                *focus=false;
            }
            ui.add_space(8.);
            let valid=!text.trim().is_empty()&&!text.chars().any(char::is_control);
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                let accent = accent(ui);
                let confirm = Button::new(RichText::new(crate::i18n::t("OK")).color(CANVAS())).corner_radius(4);
                if action_button(ui, confirm, vec2(80., 28.), valid, accent).clicked(){answer=Some(true);}
                if ui.add_sized(vec2(80.,28.),Button::new(crate::i18n::t("CANCEL"))).clicked(){answer=Some(false);}
            });
            if valid&&ui.input(|i|i.key_pressed(Key::Enter)){answer=Some(true);}
        });
    if (response.is_top_modal && !response.any_popup_open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)))&&answer.is_none(){answer=Some(false);}
    answer
}

pub fn unsaved(ctx: &Context, title: &str) -> Option<Choice> {
    choices(
        ctx,
        "unsaved",
        title,
        crate::i18n::t("Discard unsaved changes?"),
        [
            crate::i18n::t("CANCEL"),
            crate::i18n::t("Discard"),
            crate::i18n::t("Save"),
        ],
        true,
    )
    .map(|i| [Choice::Cancel, Choice::Discard, Choice::Save][i])
}

pub fn confirm(
    ctx: &Context,
    id: &str,
    title: &str,
    message: &str,
    cancel_label: &str,
    confirm_label: &str,
    destructive: bool,
) -> Option<bool> {
    choices_inner(ctx, id, title, message, &[cancel_label, confirm_label], destructive)
        .map(|index| index == 1)
}

pub fn choices(
    ctx: &Context,
    id: &str,
    title: &str,
    message: &str,
    labels: [&str; 3],
    destructive_middle: bool,
) -> Option<usize> {
    choices_inner(ctx, id, title, message, &labels, destructive_middle)
}

fn choices_inner(
    ctx: &Context,
    id: &str,
    title: &str,
    message: &str,
    labels: &[&str],
    destructive: bool,
) -> Option<usize> {
    let mut choice = None;
    let last_index = labels.len().saturating_sub(1);
    let response = Modal::new(Id::new(id))
        .frame(prompt_frame())
        .show(ctx, |ui| {
            let font = prompt_button_font();
            let widths: Vec<f32> = labels
                .iter()
                .map(|s| {
                    (ui.painter()
                        .layout_no_wrap((*s).to_owned(), font.clone(), TEXT())
                        .size()
                        .x
                        + 24.0)
                        .max(100.0)
                })
                .collect();
            let gap = 8.0;
            let total_buttons: f32 = widths.iter().sum::<f32>() + gap * (labels.len().saturating_sub(1) as f32);
            let width = (total_buttons + 120.0).max(420.0);
            let message_height = ui.painter()
                .layout(message.to_owned(), FontId::proportional(12.0), MUTED(), width - 88.0)
                .size().y;
            let available_height = (ctx.content_rect().height() - 48.0).max(172.0);
            let height = (message_height + 116.0).max(172.0).min(available_height);
            let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            question_rail(ui, r);
            ui.painter().text(r.min + vec2(64.0, 35.0), Align2::LEFT_CENTER, title, prompt_title_font(), TEXT());
            let body = Rect::from_min_max(r.min + vec2(64.0, 52.0), r.max - vec2(24.0, 64.0));
            let mut text = super::child(ui, body, (id, "message"));
            ScrollArea::vertical()
                .id_salt((id, "message-scroll"))
                .max_height(body.height())
                .auto_shrink([false, true])
                .show(&mut text, |ui| {
                    ui.add(Label::new(RichText::new(message).size(12.0).color(MUTED())).wrap());
                });
            let mut x = r.right() - 24.0 - total_buttons;
            for (i, label) in labels.iter().enumerate() {
                let rect = Rect::from_min_size(pos2(x, r.bottom() - 56.0), vec2(widths[i], 32.0));
                x += widths[i] + gap;
                let mut button = super::child(ui, rect, (id, "choice", i));
                let is_confirm = i == last_index && (labels.len() > 2 || !destructive);
                let is_destructive = destructive && ((labels.len() == 2 && i == 1) || (labels.len() == 3 && i == 1));
                let color = if is_confirm {
                    Color32::from_rgb(30, 30, 30)
                } else if is_destructive {
                    DESTRUCTIVE
                } else {
                    TEXT()
                };
                let fill = if is_confirm {
                    accent(&button)
                } else {
                    BUTTON()
                };
                let action = Button::new(RichText::new(*label).font(font.clone()).color(color)).corner_radius(4);
                if action_button(&mut button, action, rect.size(), true, fill).clicked() {
                    choice = Some(i);
                }
            }
        });
    if response.is_top_modal && !response.any_popup_open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        choice = Some(0);
    }
    choice
}
pub fn error(ctx: &Context, message: &str) -> bool {
    notice(ctx, crate::i18n::t("Operation Failed"), message)
}

pub fn notice(ctx: &Context, title: &str, message: &str) -> bool {
    let message = crate::i18n::message(message);
    let mut accepted = false;
    let response = Modal::new(Id::new("error"))
        .frame(prompt_frame())
        .show(ctx, |ui| {
            let text =
                ui.painter()
                    .layout(message, FontId::proportional(12.0), MUTED(), 336.0);
            let height = (text.size().y + 130.0).max(172.0);
            let (r, _) = ui.allocate_exact_size(vec2(420.0, height), Sense::hover());
            rail(ui, r, Color32::from_rgb(115, 66, 49), "!", DESTRUCTIVE);
            let p = ui.painter();
            p.text(r.min + vec2(64.0, 35.0), Align2::LEFT_CENTER, title, prompt_title_font(), TEXT());
            p.galley(r.min + vec2(64.0, 62.0), text, MUTED());
            let rect =
                Rect::from_min_size(pos2(r.left() + 296.0, r.bottom() - 56.0), vec2(100.0, 32.0));
            let mut button = super::child(ui, rect, "error-acknowledgement");
            let fill = accent(&button);
            let action = Button::new(
                RichText::new(crate::i18n::t("OK"))
                    .font(prompt_button_font())
                    .color(CANVAS()),
            ).corner_radius(4);
            accepted = action_button(&mut button, action, rect.size(), true, fill).clicked();
        });
    accepted || (response.is_top_modal && !response.any_popup_open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)))
}
