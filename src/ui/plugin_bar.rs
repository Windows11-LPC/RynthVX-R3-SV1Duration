use super::theme;
use crate::{
    app::App,
    plugin::AraBridgeUiStatus,
};
use eframe::egui::*;

pub(crate) fn show(app: &mut App, ui: &mut Ui) {
    if !app.host.is_plugin() {
        return;
    }
    let is_fl_studio = app
        .host
        .capabilities
        .read()
        .is_ok_and(|c| c.is_fl_studio());

    if app.host.is_ara() {
        ui.add_space(6.0);
        let attached = app.host.ara_ui.read().is_ok_and(|a| a.attached);
        let (label, fill) = if attached {
            (
                crate::i18n::t("ARA2 Active"),
                Color32::from_rgb(56, 138, 72),
            )
        } else {
            (crate::i18n::t("ARA2 FX"), theme::BUTTON())
        };
        let active_group_synced = app
            .editor
            .active_ref()
            .is_some_and(|r| app.host.is_group_ara_synced(&r.group_id));
        if active_group_synced {
            ui.label(
                RichText::new(crate::i18n::t("ARA Synced Group"))
                    .small()
                    .color(Color32::from_rgb(138, 214, 152)),
            );
            ui.add_space(4.0);
        }
        if ui
            .add(Button::new(RichText::new(label).small()).fill(fill).corner_radius(3))
            .on_hover_text(crate::i18n::t(
                "Native ARA2 Document Controller (click to inspect regions & re-extract notes)",
            ))
            .clicked()
        {
            app.ara_bridge_dialog = true;
        }
    } else if is_fl_studio {
        ui.add_space(6.0);
        let fl_link = app
            .host
            .saved_state
            .read()
            .is_ok_and(|s| s.session_configuration.fl_link_enabled);
        let btn = Button::new(RichText::new(crate::i18n::t("FL Studio Link")).small())
            .fill(if fl_link {
                theme::accent(ui).gamma_multiply(0.35)
            } else {
                theme::BUTTON()
            })
            .corner_radius(3);
        if ui
            .add(btn)
            .on_hover_text(crate::i18n::t(
                "Synchronize transport and host tempo with FL Studio",
            ))
            .clicked()
        {
            app.set_fl_link_enabled(!fl_link);
        }
    } else {
        ui.add_space(6.0);
        let status = app
            .host
            .ara_bridge_status
            .read()
            .map(|s| s.clone())
            .unwrap_or_default();
        let (label, fill) = match &status {
            AraBridgeUiStatus::Disabled => (
                crate::i18n::t("ARA Bridge: Off"),
                theme::BUTTON(),
            ),
            AraBridgeUiStatus::Searching => (
                crate::i18n::t("ARA Bridge Link"),
                Color32::from_rgb(92, 92, 102),
            ),
            AraBridgeUiStatus::Incomplete { .. } => (
                crate::i18n::t("Incomplete ARA Bridge"),
                Color32::from_rgb(176, 122, 40),
            ),
            AraBridgeUiStatus::Connected {
                document_attached: true,
                ..
            } => (
                crate::i18n::t("ARA Bridge Link"),
                Color32::from_rgb(56, 138, 72),
            ),
            AraBridgeUiStatus::Connected { .. } => (
                crate::i18n::t("Incomplete ARA Bridge"),
                Color32::from_rgb(176, 122, 40),
            ),
        };
        if ui
            .add(Button::new(RichText::new(label).small()).fill(fill).corner_radius(3))
            .clicked()
        {
            app.ara_bridge_dialog = true;
        }
    }
}
