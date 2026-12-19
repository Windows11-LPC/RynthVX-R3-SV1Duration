use crate::{
    app::App,
    ui::{icons::Icon, theme::*},
};
use eframe::egui::{text::LayoutJob, *};
use std::sync::OnceLock;

const WORDMARK_ACCENT: Color32 = Color32::from_rgb(255, 141, 134);

struct SystemInfo {
    os: String,
    cpu: String,
}

fn system_info() -> &'static SystemInfo {
    static INFO: OnceLock<SystemInfo> = OnceLock::new();
    INFO.get_or_init(|| SystemInfo {
        os: rynthvx::platform::os_name(),
        cpu: rynthvx::platform::cpu_name(),
    })
}

/// The About dialog; closes when the user clicks outside it or presses Escape.
pub fn dialog(app: &mut App, ctx: &Context) {
    if !app.about {
        return;
    }
    let modal = Modal::new(Id::new("about"))
        .frame(super::prompt::form_frame())
        .show(ctx, |ui| {
            ui.set_width(420.0);
            header(ui);
            ui.add_space(14.0);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(line.x_range(), line.center().y, Stroke::new(1.0, DIVIDER()));
            ui.add_space(12.0);
            details(ui);
        });
    if modal.should_close() {
        app.about = false;
    }
}

fn header(ui: &mut Ui) {
    ui.horizontal(|ui| {
        let (mark, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
        Icon::Brand.paint(ui, mark, Color32::WHITE);
        ui.add_space(4.0);
        let font = section_title_font();
        let font = FontId::new(26.0, font.family);
        let mut wordmark = LayoutJob::default();
        wordmark.append("Rynth", 0.0, TextFormat::simple(font.clone(), TEXT()));
        wordmark.append("VX", 0.0, TextFormat::simple(font, WORDMARK_ACCENT));
        ui.add(Label::new(wordmark).selectable(false));
        ui.add_space(4.0);
        let version = ui.painter().layout_no_wrap(
            env!("CARGO_PKG_VERSION").to_owned(),
            FontId::proportional(12.0),
            MUTED(),
        );
        let (pill, _) = ui.allocate_exact_size(version.size() + vec2(16.0, 4.0), Sense::hover());
        ui.painter().rect_stroke(pill, 9, Stroke::new(1.0, BORDER()), StrokeKind::Inside);
        ui.painter().galley(pill.center() - version.size() / 2.0, version, MUTED());
    });
}

fn details(ui: &mut Ui) {
    let info = system_info();
    let commit = env!("RYNTHVX_COMMIT");
    let build = if commit.is_empty() {
        env!("RYNTHVX_BUILD_TIME").to_owned()
    } else {
        format!("{} · {commit}", env!("RYNTHVX_BUILD_TIME"))
    };
    Grid::new("about-details")
        .num_columns(2)
        .spacing(vec2(18.0, 10.0))
        .show(ui, |ui| {
            for (label, value) in [
                ("Version", env!("CARGO_PKG_VERSION")),
                ("Build", build.as_str()),
                ("OS", info.os.as_str()),
                ("CPU", info.cpu.as_str()),
            ] {
                ui.label(RichText::new(crate::i18n::t(label)).color(MUTED()));
                ui.add(Label::new(RichText::new(value).color(TEXT())).truncate())
                    .on_hover_text(value);
                ui.end_row();
            }
        });
}
