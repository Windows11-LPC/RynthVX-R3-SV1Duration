use eframe::egui::*;
mod fonts;
mod dropdown;
pub mod library;
pub mod palette;
pub use fonts::install as fonts;
pub use palette::{Palette, Slot};

/// Corner radius of buttons, dropdowns and toggle groups, so adjacent controls round alike.
pub const CONTROL_RADIUS: u8 = 3;

/// Semantic success color; deliberately independent of the theme.
pub const GREEN: Color32 = Color32::from_rgb(125, 178, 53);

macro_rules! tokens {
    ($($name:ident => $field:ident),* $(,)?) => {
        $(
            #[allow(non_snake_case)]
            #[inline]
            pub fn $name() -> Color32 {
                palette::tokens().$field
            }
        )*
    };
}

tokens! {
    BACKGROUND => background,
    PANEL => panel,
    CANVAS => canvas,
    ROW => row,
    BLACK_ROW => black_row,
    GRID => grid,
    ROW_LINE => row_line,
    BAR_LINE => bar_line,
    BEAT_LINE => beat_line,
    SUBDIVISION_LINE => subdivision_line,
    WHITE_KEY => white_key,
    WHITE_KEY_EDGE => white_key_edge,
    WHITE_KEY_LABEL => white_key_label,
    BLACK_KEY => black_key,
    TEXT => text,
    MUTED => muted,
    ICON_TOOL => icon_tool,
    EDGE => edge,
    BORDER => border,
    BUTTON => button,
    BUTTON_HOVER => button_hover,
    BUTTON_ACTIVE => button_active,
    DIALOG => dialog,
    DIALOG_BORDER => dialog_border,
    SURFACE => surface,
    DIVIDER => divider,
}

pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().selection.stroke.color
}

/// Accent of the track kind being edited, straight from the active theme.
pub fn track_accent(instrument: bool) -> Color32 {
    let palette = palette::tokens().palette;
    palette::rgb(if instrument { palette.instrument_accent } else { palette.voice_accent })
}

pub fn set_accent(ui: &mut Ui, instrument: bool) {
    let color = track_accent(instrument);
    let fill = color.lerp_to_gamma(PANEL(), 0.7);
    if ui.ctx().style_of(Theme::Dark).visuals.selection.stroke.color != color {
        ui.ctx().style_mut_of(Theme::Dark, |style| {
            style.visuals.selection.stroke = Stroke::new(1.0, color);
            style.visuals.selection.bg_fill = fill;
        });
    }
    ui.visuals_mut().selection.stroke = Stroke::new(1.0, color);
    ui.visuals_mut().selection.bg_fill = fill;
}

pub fn section_title_font() -> FontId {
    FontId::new(12.0, FontFamily::Name("SectionTitle".into()))
}

/// Keep widget geometry identical while hovering, pressing, opening or disabling it.
pub fn set_widget_corner_radius(ui: &mut Ui, radius: u8) {
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        state.corner_radius = CornerRadius::same(radius);
    }
}

/// The app's combo box. Its options are drawn without a frame until highlighted, so the
/// theme's fractional border on that frame would nudge their text; the popup drops it.
pub fn dropdown(id_salt: impl AsIdSalt) -> dropdown::Dropdown {
    dropdown::Dropdown::new(id_salt)
}

pub fn install(ctx: &Context) {
    let mut style = Style {
        visuals: Visuals::dark(),
        ..Default::default()
    };
    style.spacing.item_spacing = vec2(6.0, 6.0);
    style.spacing.button_padding = vec2(7.0, 4.0);
    style.spacing.interact_size.y = 24.0;
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(12.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(12.0));
    ctx.set_theme(Theme::Dark);
    ctx.set_style_of(Theme::Dark, style);
    restyle(ctx);
}

/// Switches the live palette and repaints egui's own widget visuals from it.
pub fn apply(ctx: &Context, palette: Palette) {
    if palette::set(palette) {
        restyle(ctx);
        ctx.request_repaint();
    }
}

fn restyle(ctx: &Context) {
    ctx.style_mut_of(Theme::Dark, |style| {
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL();
        visuals.window_fill = PANEL();
        visuals.extreme_bg_color = BACKGROUND();
        visuals.override_text_color = Some(TEXT());
        visuals.window_stroke = Stroke::new(1.0, BORDER());
        let accent = track_accent(false);
        visuals.selection.bg_fill = accent.lerp_to_gamma(PANEL(), 0.7);
        visuals.selection.stroke = Stroke::new(1.0, accent);
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = BACKGROUND();
        widgets.noninteractive.weak_bg_fill = BACKGROUND();
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER());
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED());
        for (state, fill, foreground) in [
            (&mut widgets.inactive, BUTTON(), ICON_TOOL()),
            (&mut widgets.hovered, BUTTON_HOVER(), TEXT()),
            (&mut widgets.active, BUTTON_ACTIVE(), TEXT()),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(0.5, BORDER());
            state.fg_stroke.color = foreground;
            state.corner_radius = CornerRadius::same(CONTROL_RADIUS);
        }
        widgets.open.bg_fill = BACKGROUND();
        widgets.open.weak_bg_fill = PANEL();
        widgets.open.fg_stroke.color = TEXT();
    });
}
