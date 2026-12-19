use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GraphicsBackend {
    #[default]
    Auto,
    DirectX12,
    Vulkan,
}

impl GraphicsBackend {
    pub const ALL: [Self; 3] = [Self::Auto, Self::DirectX12, Self::Vulkan];

    pub fn platform_default() -> Self {
        if cfg!(windows) {
            Self::DirectX12
        } else {
            Self::Auto
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => crate::i18n::t("Automatic"),
            Self::DirectX12 => "DirectX 12",
            Self::Vulkan => "Vulkan",
        }
    }

    pub fn supported(self) -> bool {
        match self {
            Self::Auto => true,
            Self::DirectX12 => cfg!(windows),
            Self::Vulkan => cfg!(any(windows, target_os = "linux")),
        }
    }

    pub fn backends(self) -> wgpu::Backends {
        match self {
            Self::DirectX12 if cfg!(windows) => wgpu::Backends::DX12,
            Self::Vulkan if cfg!(any(windows, target_os = "linux")) => wgpu::Backends::VULKAN,
            _ if cfg!(windows) => wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
            _ if cfg!(target_os = "linux") => wgpu::Backends::VULKAN | wgpu::Backends::GL,
            _ => wgpu::Backends::METAL,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "dx12" | "directx-12" => Some(Self::DirectX12),
            "vulkan" => Some(Self::Vulkan),
            _ => None,
        }
    }
}

pub struct GraphicsInfo {
    pub preference_at_start: GraphicsBackend,
}

impl GraphicsInfo {
    pub fn new(preference: GraphicsBackend) -> Self {
        Self {
            preference_at_start: preference,
        }
    }
}

pub(super) fn show(app: &mut crate::app::App, ui: &mut eframe::egui::Ui) {
    super::widgets::row(ui, crate::i18n::t("UI Graphics Backend"), |ui| {
        crate::ui::theme::dropdown("graphics-backend")
            .width(ui.available_width())
            .selected_text(app.preferences.graphics_backend.label())
            .show_ui(ui, |ui| {
                for backend in GraphicsBackend::ALL
                    .into_iter()
                    .filter(|backend| backend.supported())
                {
                    ui.selectable_value(
                        &mut app.preferences.graphics_backend,
                        backend,
                        backend.label(),
                    );
                }
            });
    });
    if app.preferences.graphics_backend != app.graphics.preference_at_start {
        ui.label(crate::i18n::t(
            "Restart RynthVX to apply the graphics backend change.",
        ));
    }
}
