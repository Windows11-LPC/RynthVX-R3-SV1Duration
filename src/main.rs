#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rynthvx::{app, crash_log, synthesis, ui};

fn main() -> eframe::Result {
    if synthesis::phone_conversion::run_extraction_helper() { return Ok(()); }
    crash_log::install();
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--register-rvp") {
        let result = std::env::current_exe().map_err(|error| error.to_string())
            .and_then(|path| rynthvx::platform::file_association::register(&path));
        if let Err(error) = result {
            eprintln!("RVP registration failed: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    rynthvx::platform::file_association::register_in_background();
    let (preferences, preferences_error) = match rynthvx::settings_store::path("preferences.json")
        .and_then(|path| ui::settings::Preferences::load(&path))
    {
        Ok(preferences) => (preferences, None),
        Err(error) => (ui::settings::Preferences::default(), Some(error)),
    };
    let mut path = None;
    let mut graphics_backend = preferences.graphics_backend;
    for argument in std::env::args_os().skip(1) {
        if let Some(value) = argument.to_str().and_then(|arg| arg.strip_prefix("--graphics=")) {
            match ui::settings::GraphicsBackend::parse(value).filter(|backend| backend.supported()) {
                Some(backend) => graphics_backend = backend,
                None => {
                    eprintln!("Unsupported graphics backend: {value}");
                    return Ok(());
                }
            }
        } else if path.is_none() {
            path = Some(std::path::PathBuf::from(argument));
        }
    }
    let mut gpu = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    gpu.instance_descriptor.backends = graphics_backend.backends();
    #[cfg(windows)]
    {
        gpu.instance_descriptor.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc;
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../assets/branding/app-icon.png"
                ))
                .expect("embedded app icon must be a valid PNG"),
            )
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([820.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(gpu),
            // Strict vsync: bursts of repaint requests never draw faster than the display.
            surface: eframe::egui_wgpu::SurfaceConfig {
                present_mode: wgpu::PresentMode::Fifo,
                ..eframe::egui_wgpu::SurfaceConfig::HIGH_THROUGHPUT
            },
            ..Default::default()
        },
        ..Default::default()
    };
    eframe::run_native(
        "RynthVX",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::App::new(
                cc, path, preferences, preferences_error, graphics_backend,
            )))
        }),
    )
}
