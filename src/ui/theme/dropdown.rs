use eframe::egui::*;

/// Native ComboBox with release-based dismissal and nested-popup registration.
pub struct Dropdown {
    combo: ComboBox,
    id: IdSalt,
    close: PopupCloseBehavior,
}

impl Dropdown {
    pub fn new(id: impl AsIdSalt) -> Self {
        let id = IdSalt::new(id);
        let combo = ComboBox::from_id_salt(id)
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .popup_style(style::StyleModifier::new(|style: &mut Style| {
                let visuals = &mut style.visuals;
                visuals.selection.bg_fill = visuals.widgets.hovered.weak_bg_fill;
                visuals.selection.stroke = visuals.widgets.hovered.fg_stroke;
                for state in [
                    &mut visuals.widgets.inactive,
                    &mut visuals.widgets.hovered,
                    &mut visuals.widgets.active,
                    &mut visuals.widgets.open,
                ] {
                    state.bg_stroke = Stroke::NONE;
                }
                style.spacing.scroll.floating = false;
                style.spacing.scroll.bar_inner_margin = 6.0;
            }));
        Self {
            combo,
            // ComboBox hashes the supplied salt in its constructor.
            id: IdSalt::new(id),
            close: PopupCloseBehavior::CloseOnClick,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.combo = self.combo.width(width);
        self
    }

    pub fn selected_text(mut self, text: impl Into<WidgetText>) -> Self {
        self.combo = self.combo.selected_text(text);
        self
    }

    pub fn wrap_mode(mut self, wrap: TextWrapMode) -> Self {
        self.combo = self.combo.wrap_mode(wrap);
        self
    }

    pub fn truncate(self) -> Self {
        self.wrap_mode(TextWrapMode::Truncate)
    }

    pub fn close_behavior(mut self, close: PopupCloseBehavior) -> Self {
        self.close = close;
        self
    }

    pub fn show_ui<R>(
        self,
        ui: &mut Ui,
        contents: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<Option<R>> {
        let button_id = ui.make_persistent_id(self.id);
        let popup_id = button_id.with("popup");
        let button_click = ui.input(|input| input.pointer.any_click())
            && ui.ctx().read_response(button_id).is_some_and(|button| {
                button
                    .ctx
                    .pointer_interact_pos()
                    .is_some_and(|position| button.rect.contains(position))
            });
        if let Some(popup) = ui.ctx().read_response(popup_id)
            && self.close != PopupCloseBehavior::IgnoreClicks
            && !button_click
            && crate::ui::popup::released_outside(&popup)
        {
            Popup::close_id(ui.ctx(), popup_id);
        }
        let parent = ui.layer_id();
        let response = self.combo.show_ui(ui, |ui| {
            crate::ui::popup::register_child(ui.ctx(), parent, ui.layer_id());
            let result = contents(ui);
            if self.close == PopupCloseBehavior::CloseOnClick
                && ui.input(|input| input.pointer.any_released() && input.pointer.any_click())
                && ui.rect_contains_pointer(ui.min_rect())
            {
                ui.close();
            }
            result
        });
        if response.inner.is_some() && !Popup::is_id_open(ui.ctx(), popup_id) {
            ui.ctx().request_repaint();
        }
        response
    }
}
