//! Theme thumbnails: the main window layout rendered offscreen at 16:9.
//!
//! The layout is drawn into a private egui context sized 1280×720, tessellated and
//! rendered on the GPU into a texture that is read back, so the real window, its
//! size and the open settings stay untouched.

use crate::app::App;
use eframe::{egui::*, egui_wgpu};
use std::time::{Duration, Instant};
use wgpu as gpu;

const SIZE: Vec2 = vec2(1280.0, 720.0);
const THUMBNAIL_WIDTH: u32 = 480;
/// Async-loaded images (voice artwork) get this long to arrive before the frame is taken.
const SETTLE: Duration = Duration::from_millis(400);

/// PNG thumbnail of the workspace in the live palette.
pub(super) fn thumbnail(app: &mut App, main: &Context) -> Result<Vec<u8>, String> {
    let host = app.gpu.clone().ok_or("GPU rendering is unavailable")?;
    let (primitives, textures, pixels_per_point) = draw(app, main);
    let image = render(&host, &primitives, &textures, pixels_per_point)?;
    let small = image::imageops::resize(
        &image,
        THUMBNAIL_WIDTH,
        THUMBNAIL_WIDTH * 9 / 16,
        image::imageops::FilterType::Triangle,
    );
    let mut png = std::io::Cursor::new(Vec::new());
    small.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(png.into_inner())
}

fn draw(app: &mut App, main: &Context) -> (Vec<epaint::ClippedPrimitive>, TexturesDelta, f32) {
    let ctx = Context::default();
    egui_extras::install_image_loaders(&ctx);
    crate::ui::theme::install(&ctx);
    ctx.set_fonts(main.fonts(|fonts| fonts.definitions().clone()));
    let accent = main.style_of(Theme::Dark).visuals.selection;
    // Drawing must not leave traces in the real editor state.
    let view = app.view.clone();
    let status = app.status.clone();
    let mut textures = TexturesDelta::default();
    let start = Instant::now();
    let output = loop {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
            time: Some(start.elapsed().as_secs_f64()),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(1.0);
        let frame = ctx.run_ui(input, |ui| {
            ui.visuals_mut().selection = accent;
            app.draw_layout(ui, false);
        });
        textures.append(frame.textures_delta.clone());
        if start.elapsed() >= SETTLE || !ctx.has_requested_repaint() {
            break frame;
        }
        std::thread::sleep(Duration::from_millis(16));
    };
    app.view = view;
    app.status = status;
    let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
    (primitives, textures, output.pixels_per_point)
}

fn render(
    host: &egui_wgpu::RenderState,
    primitives: &[epaint::ClippedPrimitive],
    textures: &TexturesDelta,
    pixels_per_point: f32,
) -> Result<image::RgbaImage, String> {
    let (device, queue) = (&host.device, &host.queue);
    let format = gpu::TextureFormat::Rgba8Unorm;
    let mut renderer = egui_wgpu::Renderer::new(
        device,
        format,
        egui_wgpu::RendererOptions { dithering: false, ..Default::default() },
    );
    for (id, deltas) in &textures.set {
        for delta in deltas {
            renderer.update_texture(device, queue, *id, delta);
        }
    }
    let extent = [(SIZE.x * pixels_per_point) as u32, (SIZE.y * pixels_per_point) as u32];
    let size = gpu::Extent3d { width: extent[0], height: extent[1], depth_or_array_layers: 1 };
    let target = device.create_texture(&gpu::TextureDescriptor {
        label: Some("Theme thumbnail"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format,
        usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&gpu::TextureViewDescriptor::default());
    let row = extent[0] * 4;
    let padded_row = row.div_ceil(gpu::COPY_BYTES_PER_ROW_ALIGNMENT) * gpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&gpu::BufferDescriptor {
        label: Some("Theme thumbnail readback"),
        size: u64::from(padded_row) * u64::from(extent[1]),
        usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: extent, pixels_per_point };
    let mut encoder = device.create_command_encoder(&gpu::CommandEncoderDescriptor { label: Some("Theme thumbnail") });
    let callbacks = renderer.update_buffers(device, queue, &mut encoder, primitives, &screen);
    {
        let pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("Theme thumbnail"),
            color_attachments: &[Some(gpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: gpu::Operations { load: gpu::LoadOp::Clear(gpu::Color::BLACK), store: gpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        renderer.render(&mut pass.forget_lifetime(), primitives, &screen);
    }
    encoder.copy_texture_to_buffer(
        gpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: gpu::Origin3d::ZERO,
            aspect: gpu::TextureAspect::All,
        },
        gpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(extent[1]),
            },
        },
        size,
    );
    queue.submit(callbacks.into_iter().chain([encoder.finish()]));
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(gpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device.poll(gpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
    receiver
        .recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let mut pixels = Vec::with_capacity((row * extent[1]) as usize);
    {
        let mapped = slice.get_mapped_range().map_err(|e| format!("{e:?}"))?;
        for line in mapped.chunks(padded_row as usize) {
            pixels.extend_from_slice(&line[..row as usize]);
        }
    }
    buffer.unmap();
    target.destroy();
    image::RgbaImage::from_raw(extent[0], extent[1], pixels).ok_or_else(|| "thumbnail readback size mismatch".into())
}
