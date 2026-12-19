use crate::{
    session::PluginSession,
    view_input::{
        button_event, current_modifiers, cursor_resource, lparam_pos, merge_modifiers,
        push_key_event, push_vst3_key_event, read_clipboard_text, vst3_modifiers_to_egui,
        write_clipboard_text,
    },
};
use raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, Win32WindowHandle,
    WindowsDisplayHandle,
};
use rynthvx::{
    app::App,
    eframe::{
        egui::{
            self, Context, Event, MouseWheelUnit, OutputCommand, PointerButton, Pos2, RawInput,
            Rect, TextureId, TouchPhase, Vec2, ViewportCommand, vec2,
        },
        egui_wgpu::{
            self, RenderState, RendererOptions, SurfaceConfig, SurfaceErrorAction,
            WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew,
        },
    },
    plugin::{
        DEFAULT_PLUGIN_WINDOW_HEIGHT, DEFAULT_PLUGIN_WINDOW_WIDTH, MIN_PLUGIN_WINDOW_HEIGHT,
        MIN_PLUGIN_WINDOW_HEIGHT_CONDENSED, MIN_PLUGIN_WINDOW_WIDTH,
    },
    ui,
};
use std::{
    ffi::c_void,
    num::NonZeroIsize,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use vst3::{
    Class, ComPtr, ComRef, ComWrapper,
    Steinberg::{
        FIDString, IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewContentScaleSupport,
        IPlugViewContentScaleSupportTrait, IPlugViewTrait, TBool, ViewRect, char16, int16,
        kInvalidArgument, kResultFalse, kResultOk, kResultTrue, tresult,
    },
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
            PAINTSTRUCT, ValidateRect,
        },
        System::LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN,
            GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleHandleExW,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_LBUTTON, VK_MBUTTON,
                VK_RBUTTON,
            },
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                CS_DBLCLKS, CreateWindowExW, DLGC_WANTALLKEYS, DLGC_WANTARROWS, DLGC_WANTCHARS,
                DLGC_WANTTAB, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
                GetWindowLongPtrW, HTCLIENT, KillTimer, LoadCursorW, MoveWindow, PostMessageW,
                RegisterClassExW, SWP_NOACTIVATE, SWP_NOZORDER, SetCursor, SetTimer,
                SetWindowLongPtrW, SetWindowPos, WHEEL_DELTA, WM_APP, WM_CHAR, WM_DESTROY,
                WM_DPICHANGED, WM_ERASEBKGND, WM_GETDLGCODE, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
                WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
                WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN,
                WM_RBUTTONUP, WM_SETCURSOR, WM_SETFOCUS, WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP,
                WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_VISIBLE,
            },
        },
    },
    core::{PCWSTR, w},
};

const WINDOW_CLASS_NAME: PCWSTR = w!("RynthVPluginHostWindowClass");
const WM_APP_REPAINT: u32 = WM_APP + 0x21;
const WM_MOUSELEAVE: u32 = 0x02A3;
const REPAINT_TIMER_ID: usize = 1;
const POLL_TIMER_ID: usize = 2;

static CLASS_REGISTERED: OnceLock<Result<isize, String>> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
struct Win32TargetHandle {
    hwnd: isize,
    hinstance: isize,
}

impl HasDisplayHandle for Win32TargetHandle {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        let raw = RawDisplayHandle::Windows(WindowsDisplayHandle::new());
        Ok(unsafe { raw_window_handle::DisplayHandle::borrow_raw(raw) })
    }
}

impl HasWindowHandle for Win32TargetHandle {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let ptr = NonZeroIsize::new(self.hwnd)
            .ok_or(raw_window_handle::HandleError::Unavailable)?;
        let mut handle = Win32WindowHandle::new(ptr);
        handle.hinstance = NonZeroIsize::new(self.hinstance);
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

fn current_module_hinstance() -> isize {
    let mut hmodule = HMODULE::default();
    let ok = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(current_module_hinstance as *const () as *const u16),
            &mut hmodule,
        )
    };
    if ok.is_ok() {
        hmodule.0 as isize
    } else {
        0
    }
}

/// Pins the hosting VST3 DLL module in memory once runtime worker pools (`rayon`, `wgpu`,
/// `VoiceLibrary`) have been initialized, preventing `FreeLibrary` from unmapping `.text`
/// pages while OS thread-pool workers remain alive.
pub fn pin_dll_for_worker_pools() {
    static PINNED: OnceLock<()> = OnceLock::new();
    PINNED.get_or_init(|| {
        let mut hmodule = HMODULE::default();
        let _ = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
                PCWSTR(pin_dll_for_worker_pools as *const () as *const u16),
                &mut hmodule,
            )
        };
    });
}

fn ensure_window_class() -> Result<isize, String> {
    CLASS_REGISTERED
        .get_or_init(|| {
            let hinst = current_module_hinstance();
            let hinstance = HINSTANCE(hinst as *mut c_void);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(plugin_wnd_proc),
                hInstance: hinstance,
                hCursor: unsafe { LoadCursorW(None, windows::Win32::UI::WindowsAndMessaging::IDC_ARROW).ok() }
                    .unwrap_or_default(),
                lpszClassName: WINDOW_CLASS_NAME,
                ..Default::default()
            };
            let atom = unsafe { RegisterClassExW(&wc) };
            if atom == 0 {
                return Err("Failed to register RynthV plugin Win32 window class".into());
            }
            Ok(hinst)
        })
        .clone()
}

struct GpuSurfaceState {
    render_state: RenderState,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    on_surface_status: Arc<dyn Fn(&wgpu::CurrentSurfaceTexture) -> SurfaceErrorAction + Send + Sync>,
    pending_free: Vec<TextureId>,
}

impl GpuSurfaceState {
    fn configure(&mut self, width: u32, height: u32) {
        self.surface_config.width = width.max(1);
        self.surface_config.height = height.max(1);
        self.surface
            .configure(&self.render_state.device, &self.surface_config);
    }
}

struct ViewRuntimeState {
    session: Arc<PluginSession>,
    plug_view: *mut IPlugView,
    plug_frame: Option<ComPtr<IPlugFrame>>,
    hwnd: HWND,
    width_px: u32,
    height_px: u32,
    scale_factor: f32,
    start_time: Instant,
    egui_ctx: Context,
    pending_events: Vec<Event>,
    current_cursor: egui::CursorIcon,
    tracking_mouse_leave: bool,
    scheduled_repaint_ms: Option<u64>,
    is_painting: bool,
    gpu: Option<GpuSurfaceState>,
}

impl ViewRuntimeState {
    /// Physical pixels per egui point: the host DPI scale times the interface
    /// zoom, matching the `pixels_per_point` egui renders with.
    fn pixels_per_point(&self) -> f32 {
        self.scale_factor.max(0.25) * self.egui_ctx.zoom_factor()
    }

    fn logical_size(&self) -> Vec2 {
        let s = self.pixels_per_point();
        vec2(self.width_px.max(1) as f32 / s, self.height_px.max(1) as f32 / s)
    }

    fn push_event(&mut self, event: Event) {
        self.pending_events.push(event);
    }

    fn request_paint(&self) {
        let _ = unsafe { InvalidateRect(Some(self.hwnd), None, false) };
    }

    fn handle_resize(&mut self, width_px: u32, height_px: u32) {
        let w = width_px.max(1);
        let h = height_px.max(1);
        if w == self.width_px && h == self.height_px {
            return;
        }
        self.width_px = w;
        self.height_px = h;
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.configure(w, h);
        }
        if let Ok(mut saved) = self.session.host.saved_state.write() {
            let s = self.scale_factor.max(0.25);
            saved.set_window_size((w as f32 / s).round() as u32, (h as f32 / s).round() as u32);
        }
        self.request_paint();
    }

    fn handle_scale_change(&mut self, factor: f32) {
        let clamped = if factor.is_finite() {
            factor.clamp(0.5, 4.0)
        } else {
            1.0
        };
        if (self.scale_factor - clamped).abs() < 0.001 {
            return;
        }
        // The next frame reports the new scale as `native_pixels_per_point`;
        // the interface zoom stays untouched.
        self.scale_factor = clamped;
        self.request_paint();
    }

    fn paint(&mut self) {
        if self.width_px == 0 || self.height_px == 0 || self.is_painting {
            return;
        }
        self.is_painting = true;

        let mut app_guard = match self.session.shared_app.try_lock() {
            Ok(guard) => guard,
            Err(_) => {
                self.is_painting = false;
                unsafe {
                    SetTimer(Some(self.hwnd), REPAINT_TIMER_ID, 16, None);
                }
                return;
            }
        };
        let Some(app) = app_guard.app.as_mut() else {
            self.is_painting = false;
            return;
        };

        // Hosts consume modifier key presses, so egui would never see Ctrl,
        // Shift or Alt change; report the live keyboard state every frame.
        let mut events = vec![Event::ModifiersChanged(current_modifiers())];
        events.append(&mut self.pending_events);
        let scale = self.scale_factor.max(0.25);
        let mut raw_input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.logical_size())),
            max_texture_side: self
                .gpu
                .as_ref()
                .map(|g| g.render_state.device.limits().max_texture_dimension_2d as usize),
            time: Some(self.start_time.elapsed().as_secs_f64()),
            predicted_dt: 1.0 / 60.0,
            events,
            focused: true,
            ..Default::default()
        };
        raw_input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(scale);

        let full_output = self.egui_ctx.run_ui(raw_input, |ui| {
            app.render_ui(ui);
        });

        let requested_resize = self.session.host.take_window_resize();
        drop(app_guard);
        self.session.dispatch_host_commands();

        self.current_cursor = full_output.platform_output.cursor_icon;
        for cmd in &full_output.platform_output.commands {
            match cmd {
                OutputCommand::CopyText(text) => write_clipboard_text(text),
                OutputCommand::OpenUrl(open) => {
                    let wide: Vec<u16> =
                        open.url.encode_utf16().chain(std::iter::once(0)).collect();
                    unsafe {
                        ShellExecuteW(
                            Some(self.hwnd),
                            w!("open"),
                            PCWSTR(wide.as_ptr()),
                            PCWSTR::null(),
                            PCWSTR::null(),
                            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
                        );
                    }
                }
                OutputCommand::CopyImage(_) => {}
            }
        }

        let root_viewport = full_output.viewport_output.get(&egui::ViewportId::ROOT);
        if root_viewport.is_some_and(|o| o.commands.contains(&ViewportCommand::RequestPaste))
            && let Some(text) = read_clipboard_text()
        {
            self.push_event(Event::Paste(text));
            self.request_paint();
        }
        let repaint_delay = root_viewport
            .map(|o| o.repaint_delay)
            .unwrap_or(Duration::MAX);

        let mut textures_delta = full_output.textures_delta;
        if let Some(gpu) = self.gpu.as_mut() {
            let mut free_now = std::mem::take(&mut gpu.pending_free);
            {
                let mut renderer = gpu.render_state.renderer.write();
                for (id, deltas) in &textures_delta.set {
                    for delta in deltas {
                        renderer.update_texture(
                            &gpu.render_state.device,
                            &gpu.render_state.queue,
                            *id,
                            delta,
                        );
                    }
                }
                for id in free_now.drain(..) {
                    renderer.free_texture(&id);
                }
            }
            gpu.pending_free = textures_delta.free.drain().collect();
            textures_delta.clear();

            let paint_jobs = self
                .egui_ctx
                .tessellate(full_output.shapes, full_output.pixels_per_point);
            let screen_descriptor = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [self.width_px.max(1), self.height_px.max(1)],
                pixels_per_point: full_output.pixels_per_point.max(0.25),
            };

            let current_tex = match gpu.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(tex) => Some(tex),
                wgpu::CurrentSurfaceTexture::Suboptimal(tex) => {
                    gpu.configure(self.width_px, self.height_px);
                    Some(tex)
                }
                other => {
                    if matches!((gpu.on_surface_status)(&other), SurfaceErrorAction::Reconfigure) {
                        gpu.configure(self.width_px, self.height_px);
                    }
                    None
                }
            };

            if let Some(frame) = current_tex {
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let mut encoder = gpu
                    .render_state
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("rynthv-vst3-egui-encoder"),
                    });

                let callback_cmds = {
                    let mut renderer = gpu.render_state.renderer.write();
                    renderer.update_buffers(
                        &gpu.render_state.device,
                        &gpu.render_state.queue,
                        &mut encoder,
                        &paint_jobs,
                        &screen_descriptor,
                    )
                };

                {
                    let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("rynthv-vst3-egui-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            depth_slice: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 0.08,
                                    g: 0.08,
                                    b: 0.1,
                                    a: 1.0,
                                }),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        occlusion_query_set: None,
                        timestamp_writes: None,
                        multiview_mask: None,
                    });
                    let mut rpass = rpass.forget_lifetime();
                    let renderer = gpu.render_state.renderer.read();
                    renderer.render(&mut rpass, &paint_jobs, &screen_descriptor);
                }

                let mut cmds = callback_cmds;
                cmds.push(encoder.finish());
                gpu.render_state.queue.submit(cmds);
                gpu.render_state.queue.present(frame);
            }
        } else {
            textures_delta.clear();
        }

        if let Some((req_w, req_h)) = requested_resize
            && let Some(frame) = self.plug_frame.as_ref()
        {
            let s = self.scale_factor.max(0.25);
            let mut rect = ViewRect {
                left: 0,
                top: 0,
                right: (req_w as f32 * s).round() as i32,
                bottom: (req_h as f32 * s).round() as i32,
            };
            unsafe {
                frame.resizeView(self.plug_view, &mut rect);
            }
        }

        if repaint_delay.is_zero() {
            let _ = unsafe { PostMessageW(Some(self.hwnd), WM_APP_REPAINT, WPARAM(0), LPARAM(0)) };
        } else if repaint_delay < Duration::from_secs(60) {
            let ms = repaint_delay.as_millis().clamp(10, 60_000) as u32;
            self.scheduled_repaint_ms = Some(u64::from(ms));
            unsafe {
                SetTimer(Some(self.hwnd), REPAINT_TIMER_ID, ms, None);
            }
        } else {
            self.scheduled_repaint_ms = None;
            let _ = unsafe { KillTimer(Some(self.hwnd), REPAINT_TIMER_ID) };
        }
        self.is_painting = false;
    }
}

fn init_gpu_for_hwnd(
    hwnd: HWND,
    hinstance: isize,
    width_px: u32,
    height_px: u32,
    backend: ui::settings::GraphicsBackend,
) -> Option<GpuSurfaceState> {
    let target = Win32TargetHandle {
        hwnd: hwnd.0 as isize,
        hinstance,
    };
    let mut setup_new = WgpuSetupCreateNew::without_display_handle();
    setup_new.instance_descriptor.backends = backend.backends();
    setup_new.instance_descriptor.backend_options.dx12.shader_compiler =
        wgpu::Dx12Compiler::Fxc;
    setup_new.display_handle = Some(Box::new(target));

    let wgpu_config = WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(setup_new),
        surface: SurfaceConfig {
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: Some(1),
        },
        ..Default::default()
    };

    let instance = pollster::block_on(wgpu_config.wgpu_setup.new_instance());
    let surface_target = unsafe { wgpu::SurfaceTargetUnsafe::from_window(&target).ok()? };
    let surface = unsafe { instance.create_surface_unsafe(surface_target).ok()? };
    let render_state = pollster::block_on(RenderState::create(
        &wgpu_config,
        &instance,
        Some(&surface),
        RendererOptions::default(),
    ))
    .ok()?;

    let caps = surface.get_capabilities(&render_state.adapter);
    let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
        wgpu::PresentMode::Fifo
    } else {
        caps.present_modes
            .first()
            .copied()
            .unwrap_or(wgpu::PresentMode::Fifo)
    };
    let alpha_mode = caps
        .alpha_modes
        .first()
        .copied()
        .unwrap_or(wgpu::CompositeAlphaMode::Opaque);

    let default_cfg = surface.get_default_config(
        &render_state.adapter,
        width_px.max(1),
        height_px.max(1),
    )?;
    let surface_config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: render_state.target_format,
        width: width_px.max(1),
        height: height_px.max(1),
        present_mode,
        desired_maximum_frame_latency: 1,
        alpha_mode,
        view_formats: vec![render_state.target_format],
        ..default_cfg
    };
    surface.configure(&render_state.device, &surface_config);

    Some(GpuSurfaceState {
        render_state,
        surface,
        surface_config,
        on_surface_status: wgpu_config.on_surface_status,
        pending_free: Vec::new(),
    })
}

fn load_preferences() -> (ui::settings::Preferences, Option<String>) {
    match rynthvx::settings_store::path("preferences.json")
        .and_then(|path| ui::settings::Preferences::load(&path))
    {
        Ok(prefs) => (prefs, None),
        Err(err) => (ui::settings::Preferences::default(), Some(err)),
    }
}

unsafe fn state_from_hwnd<'a>(hwnd: HWND) -> Option<&'a mut ViewRuntimeState> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut ViewRuntimeState;
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { &mut *ptr })
    }
}

unsafe extern "system" fn plugin_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(state) = (unsafe { state_from_hwnd(hwnd) }) else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };

    match msg {
        WM_GETDLGCODE => LRESULT(
            (DLGC_WANTALLKEYS | DLGC_WANTARROWS | DLGC_WANTCHARS | DLGC_WANTTAB) as isize,
        ),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if state.gpu.is_none() {
                let mut rc = RECT::default();
                let _ = unsafe { GetClientRect(hwnd, &mut rc) };
                let brush = unsafe { CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x001A1616)) };
                unsafe {
                    FillRect(hdc, &rc, brush);
                    let _ = DeleteObject(brush.into());
                }
            }
            unsafe {
                let _ = EndPaint(hwnd, &ps);
                let _ = ValidateRect(Some(hwnd), None);
            }
            state.paint();
            LRESULT(0)
        }
        WM_APP_REPAINT => {
            state.request_paint();
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == REPAINT_TIMER_ID {
                let _ = unsafe { KillTimer(Some(hwnd), REPAINT_TIMER_ID) };
                state.scheduled_repaint_ms = None;
                state.request_paint();
            } else if wparam.0 == POLL_TIMER_ID {
                state.session.dispatch_host_commands();
                let has_pending_ui_events = state.session.host.has_pending_ui_events();
                if has_pending_ui_events
                    || state.session.host.take_transport_dirty()
                    || state.session.host.is_host_playing()
                    || state.session.host.take_window_resize().is_some()
                {
                    state.request_paint();
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            let w = (lparam.0 as u32) & 0xffff;
            let h = ((lparam.0 as u32) >> 16) & 0xffff;
            if w > 0 && h > 0 {
                state.handle_resize(w, h);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = (wparam.0 as u32) & 0xffff;
            if dpi > 0 {
                state.handle_scale_change(dpi as f32 / 96.0);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !state.tracking_mouse_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                state.tracking_mouse_leave = unsafe { TrackMouseEvent(&mut tme).is_ok() };
            }
            let pos = lparam_pos(lparam, state.pixels_per_point());
            state.push_event(Event::PointerMoved(pos));
            state.request_paint();
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse_leave = false;
            state.push_event(Event::PointerGone);
            state.request_paint();
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let _ = unsafe { SetFocus(Some(hwnd)) };
            let pos = lparam_pos(lparam, state.pixels_per_point());
            state.push_event(button_event(pos, PointerButton::Primary, true));
            state.request_paint();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let pos = lparam_pos(lparam, state.pixels_per_point());
            state.push_event(button_event(pos, PointerButton::Primary, false));
            state.request_paint();
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let _ = unsafe { SetFocus(Some(hwnd)) };
            let pos = lparam_pos(lparam, state.pixels_per_point());
            state.push_event(button_event(pos, PointerButton::Secondary, true));
            state.request_paint();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let pos = lparam_pos(lparam, state.pixels_per_point());
            state.push_event(button_event(pos, PointerButton::Secondary, false));
            state.request_paint();
            LRESULT(0)
        }
        WM_MBUTTONDOWN => {
            let _ = unsafe { SetFocus(Some(hwnd)) };
            let pos = lparam_pos(lparam, state.pixels_per_point());
            state.push_event(button_event(pos, PointerButton::Middle, true));
            state.request_paint();
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let pos = lparam_pos(lparam, state.pixels_per_point());
            state.push_event(button_event(pos, PointerButton::Middle, false));
            state.request_paint();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as f32 / (WHEEL_DELTA as f32);
            state.push_event(Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0.0, delta * 3.0),
                phase: TouchPhase::Move,
                modifiers: current_modifiers(),
            });
            state.request_paint();
            LRESULT(0)
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam.0 >> 16) as u16 as i16) as f32 / (WHEEL_DELTA as f32);
            state.push_event(Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(-delta * 3.0, 0.0),
                phase: TouchPhase::Move,
                modifiers: current_modifiers(),
            });
            state.request_paint();
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = (wparam.0 & 0xffff) as u16;
            let repeat = (lparam.0 & (1 << 30)) != 0;
            let mods = current_modifiers();
            let mut events = std::mem::take(&mut state.pending_events);
            push_key_event(&mut events, vk, true, repeat, mods);
            state.pending_events = events;
            state.request_paint();
            if vk == VK_LBUTTON.0 || vk == VK_RBUTTON.0 || vk == VK_MBUTTON.0 {
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_KEYUP | WM_SYSKEYUP => {
            let vk = (wparam.0 & 0xffff) as u16;
            let mods = current_modifiers();
            let mut events = std::mem::take(&mut state.pending_events);
            push_key_event(&mut events, vk, false, false, mods);
            state.pending_events = events;
            state.request_paint();
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32((wparam.0 & 0xffff) as u32)
                && !ch.is_control()
            {
                state.push_event(Event::Text(ch.to_string()));
                state.request_paint();
            }
            LRESULT(0)
        }
        WM_SETFOCUS => {
            state.push_event(Event::WindowFocused(true));
            state.request_paint();
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            state.push_event(Event::WindowFocused(false));
            state.request_paint();
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 as u32 & 0xffff) as i32 == HTCLIENT as i32 {
                if let Some(res) = cursor_resource(state.current_cursor) {
                    if let Ok(cursor) = unsafe { LoadCursorW(None, res) } {
                        unsafe {
                            SetCursor(Some(cursor));
                        }
                    }
                } else {
                    unsafe {
                        SetCursor(None);
                    }
                }
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_DESTROY => LRESULT(0),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub struct PluginPlugView {
    session: Arc<PluginSession>,
    runtime: std::sync::Mutex<Option<Box<ViewRuntimeState>>>,
    frame: std::sync::Mutex<Option<ComPtr<IPlugFrame>>>,
    scale_factor: std::sync::Mutex<f32>,
    size_px: std::sync::Mutex<(i32, i32)>,
    self_view_ptr: std::sync::atomic::AtomicPtr<IPlugView>,
}

impl Class for PluginPlugView {
    type Interfaces = (IPlugView, IPlugViewContentScaleSupport);
}

impl PluginPlugView {
    pub fn new(session: Arc<PluginSession>) -> ComWrapper<Self> {
        let (w, h) = session
            .host
            .saved_state
            .read()
            .map_or((DEFAULT_PLUGIN_WINDOW_WIDTH, DEFAULT_PLUGIN_WINDOW_HEIGHT), |s| {
                s.window_size()
            });
        let wrapper = ComWrapper::new(Self {
            session,
            runtime: std::sync::Mutex::new(None),
            frame: std::sync::Mutex::new(None),
            scale_factor: std::sync::Mutex::new(1.0),
            size_px: std::sync::Mutex::new((w as i32, h as i32)),
            self_view_ptr: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
        });
        if let Some(view_ref) = wrapper.as_com_ref::<IPlugView>() {
            wrapper
                .self_view_ptr
                .store(view_ref.as_ptr(), std::sync::atomic::Ordering::Release);
        }
        wrapper
    }

    fn min_size_px(&self, scale: f32) -> (i32, i32) {
        let condensed = self
            .session
            .host
            .saved_state
            .read()
            .is_ok_and(|s| s.session_configuration.condensed_menu_bar);
        let min_h = if condensed {
            MIN_PLUGIN_WINDOW_HEIGHT_CONDENSED
        } else {
            MIN_PLUGIN_WINDOW_HEIGHT
        };
        (
            (MIN_PLUGIN_WINDOW_WIDTH as f32 * scale).round() as i32,
            (min_h as f32 * scale).round() as i32,
        )
    }

    unsafe fn attached_impl(&self, parent: *mut c_void, r#type: FIDString) -> tresult {
        if parent.is_null() || r#type.is_null() {
            return kInvalidArgument;
        }
        let kind = unsafe { crate::read_cstr(r#type) };
        if kind != "HWND" {
            return kResultFalse;
        }
        let Ok(hinst) = ensure_window_class() else {
            return kResultFalse;
        };

        let parent_hwnd = HWND(parent);
        let parent_dpi = unsafe { GetDpiForWindow(parent_hwnd) };
        let initial_scale = if parent_dpi > 0 {
            parent_dpi as f32 / 96.0
        } else {
            self.scale_factor.lock().map_or(1.0, |s| *s)
        };
        if let Ok(mut slot) = self.scale_factor.lock() {
            *slot = initial_scale;
        }

        let (logical_w, logical_h) = self
            .session
            .host
            .saved_state
            .read()
            .map_or((DEFAULT_PLUGIN_WINDOW_WIDTH, DEFAULT_PLUGIN_WINDOW_HEIGHT), |s| {
                s.window_size()
            });
        let width_px = (logical_w as f32 * initial_scale).round().max(1.0) as i32;
        let height_px = (logical_h as f32 * initial_scale).round().max(1.0) as i32;
        if let Ok(mut sz) = self.size_px.lock() {
            *sz = (width_px, height_px);
        }

        let hwnd = match unsafe {
            CreateWindowExW(
                Default::default(),
                WINDOW_CLASS_NAME,
                w!("RynthVX"),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                0,
                0,
                width_px,
                height_px,
                Some(parent_hwnd),
                None,
                Some(HINSTANCE(hinst as *mut c_void)),
                None,
            )
        } {
            Ok(h) => h,
            Err(_) => return kResultFalse,
        };

        let (preferences, preferences_error) = load_preferences();
        let backend = preferences.graphics_backend;
        let gpu = init_gpu_for_hwnd(hwnd, hinst, width_px as u32, height_px as u32, backend);
        let render_state_opt = gpu.as_ref().map(|g| g.render_state.clone());

        let egui_ctx = Context::default();

        {
            let mut app_guard = match self.session.shared_app.lock() {
                Ok(g) => g,
                Err(_) => {
                    let _ = unsafe { DestroyWindow(hwnd) };
                    return kResultFalse;
                }
            };
            let headless_project = self.session.take_headless_project();
            let external_path = self.session.host.external_project_path();
            if let Some(app) = app_guard.app.as_mut() {
                app.reattach_gpu(&egui_ctx, render_state_opt);
                if let Some(proj) = headless_project {
                    app.apply_loaded_project(proj, external_path, false);
                }
            } else {
                let mut app = App::new_in_context(
                    &egui_ctx,
                    render_state_opt,
                    Arc::clone(&self.session.host),
                    external_path.clone(),
                    preferences,
                    preferences_error,
                    backend,
                );
                if let Some(proj) = headless_project {
                    app.apply_loaded_project(proj, external_path, false);
                }
                app_guard.app = Some(app);
            }
        }

        let hwnd_raw = hwnd.0 as isize;
        egui_ctx.set_request_repaint_callback(move |info| {
            let target = HWND(hwnd_raw as *mut c_void);
            if info.delay.is_zero() {
                let _ = unsafe { PostMessageW(Some(target), WM_APP_REPAINT, WPARAM(0), LPARAM(0)) };
            } else {
                let _ = unsafe { PostMessageW(Some(target), WM_APP_REPAINT, WPARAM(0), LPARAM(0)) };
            }
        });
        self.session.host.set_repaint_hook(Some(Box::new(move || {
            let target = HWND(hwnd_raw as *mut c_void);
            let _ = unsafe { PostMessageW(Some(target), WM_APP_REPAINT, WPARAM(0), LPARAM(0)) };
        })));

        let com_ptr = self.com_wrapper_ptr();
        let plug_frame = self.frame.lock().ok().and_then(|g| g.clone());
        let mut boxed = Box::new(ViewRuntimeState {
            session: Arc::clone(&self.session),
            plug_view: com_ptr,
            plug_frame,
            hwnd,
            width_px: width_px as u32,
            height_px: height_px as u32,
            scale_factor: initial_scale,
            start_time: Instant::now(),
            egui_ctx,
            pending_events: Vec::new(),
            current_cursor: egui::CursorIcon::Default,
            tracking_mouse_leave: false,
            scheduled_repaint_ms: None,
            is_painting: false,
            gpu,
        });

        let raw_ptr = &mut *boxed as *mut ViewRuntimeState;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);
            SetTimer(Some(hwnd), POLL_TIMER_ID, 16, None);
        }
        boxed.paint();

        if let Ok(mut rt) = self.runtime.lock() {
            *rt = Some(boxed);
        }
        self.session
            .view_attached
            .store(true, std::sync::atomic::Ordering::Release);

        kResultOk
    }

    fn com_wrapper_ptr(&self) -> *mut IPlugView {
        self.self_view_ptr
            .load(std::sync::atomic::Ordering::Acquire)
    }

    fn handle_vst3_key(
        &self,
        key: char16,
        key_code: int16,
        modifiers: int16,
        pressed: bool,
    ) -> tresult {
        let mods = merge_modifiers(vst3_modifiers_to_egui(modifiers), current_modifiers());
        let mut handled = false;
        if let Ok(mut rt) = self.runtime.lock()
            && let Some(state) = rt.as_deref_mut()
        {
            let mut events = std::mem::take(&mut state.pending_events);
            handled = push_vst3_key_event(&mut events, key as u16, key_code, pressed, mods);
            state.pending_events = events;
            if handled {
                state.request_paint();
            }
        }
        if handled { kResultOk } else { kResultFalse }
    }
}

impl IPlugViewTrait for PluginPlugView {
    unsafe fn isPlatformTypeSupported(&self, r#type: FIDString) -> tresult {
        if r#type.is_null() {
            return kInvalidArgument;
        }
        if unsafe { crate::read_cstr(r#type) } == "HWND" {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn attached(&self, parent: *mut c_void, r#type: FIDString) -> tresult {
        unsafe { self.attached_impl(parent, r#type) }
    }

    unsafe fn removed(&self) -> tresult {
        self.session
            .view_attached
            .store(false, std::sync::atomic::Ordering::Release);
        self.session.host.set_repaint_hook(None);
        if let Ok(mut app_guard) = self.session.shared_app.lock()
            && let Some(app) = app_guard.app.as_mut()
        {
            app.on_exit_cleanup();
            app.reattach_gpu(&Context::default(), None);
        }
        if let Ok(mut rt) = self.runtime.lock()
            && let Some(mut state) = rt.take()
        {
            unsafe {
                let _ = KillTimer(Some(state.hwnd), REPAINT_TIMER_ID);
                let _ = KillTimer(Some(state.hwnd), POLL_TIMER_ID);
                SetWindowLongPtrW(state.hwnd, GWLP_USERDATA, 0);
            }
            // Drop wgpu surface and device before destroying the child HWND.
            state.gpu.take();
            let _ = unsafe { DestroyWindow(state.hwnd) };
        }
        kResultOk
    }

    unsafe fn onWheel(&self, distance: f32) -> tresult {
        if let Ok(mut rt) = self.runtime.lock()
            && let Some(state) = rt.as_deref_mut()
        {
            state.push_event(Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: vec2(0.0, distance * 3.0),
                phase: TouchPhase::Move,
                modifiers: current_modifiers(),
            });
            state.request_paint();
        }
        kResultOk
    }

    unsafe fn onKeyDown(&self, key: char16, key_code: int16, modifiers: int16) -> tresult {
        self.handle_vst3_key(key, key_code, modifiers, true)
    }

    unsafe fn onKeyUp(&self, key: char16, key_code: int16, modifiers: int16) -> tresult {
        self.handle_vst3_key(key, key_code, modifiers, false)
    }

    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        if size.is_null() {
            return kInvalidArgument;
        }
        let (w, h) = self.size_px.lock().map_or(
            (
                DEFAULT_PLUGIN_WINDOW_WIDTH as i32,
                DEFAULT_PLUGIN_WINDOW_HEIGHT as i32,
            ),
            |g| *g,
        );
        unsafe {
            (*size) = ViewRect {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
        }
        kResultOk
    }

    unsafe fn onSize(&self, new_size: *mut ViewRect) -> tresult {
        if new_size.is_null() {
            return kInvalidArgument;
        }
        let rect = unsafe { *new_size };
        let w = (rect.right - rect.left).max(1);
        let h = (rect.bottom - rect.top).max(1);
        if let Ok(mut sz) = self.size_px.lock() {
            *sz = (w, h);
        }
        if let Ok(mut rt) = self.runtime.lock()
            && let Some(state) = rt.as_deref_mut()
        {
            unsafe {
                let _ = MoveWindow(state.hwnd, 0, 0, w, h, false);
                let _ = SetWindowPos(
                    state.hwnd,
                    None,
                    0,
                    0,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            state.handle_resize(w as u32, h as u32);
        }
        kResultOk
    }

    unsafe fn onFocus(&self, state_bool: TBool) -> tresult {
        if let Ok(mut rt) = self.runtime.lock()
            && let Some(state) = rt.as_deref_mut()
        {
            if state_bool != 0 {
                let _ = unsafe { SetFocus(Some(state.hwnd)) };
            }
            state.push_event(Event::WindowFocused(state_bool != 0));
            state.request_paint();
        }
        kResultOk
    }

    unsafe fn setFrame(&self, frame: *mut IPlugFrame) -> tresult {
        let ptr = unsafe { ComRef::from_raw(frame) }.map(|f| f.to_com_ptr());
        if let Ok(mut slot) = self.frame.lock() {
            *slot = ptr.clone();
        }
        if let Ok(mut rt) = self.runtime.lock()
            && let Some(state) = rt.as_deref_mut()
        {
            state.plug_frame = ptr;
        }
        kResultOk
    }

    unsafe fn canResize(&self) -> tresult {
        kResultTrue
    }

    unsafe fn checkSizeConstraint(&self, rect: *mut ViewRect) -> tresult {
        if rect.is_null() {
            return kInvalidArgument;
        }
        let scale = self.scale_factor.lock().map_or(1.0, |s| *s);
        let (min_w, min_h) = self.min_size_px(scale);
        unsafe {
            let w = ((*rect).right - (*rect).left).max(min_w);
            let h = ((*rect).bottom - (*rect).top).max(min_h);
            (*rect).right = (*rect).left + w;
            (*rect).bottom = (*rect).top + h;
        }
        kResultOk
    }
}

impl IPlugViewContentScaleSupportTrait for PluginPlugView {
    unsafe fn setContentScaleFactor(&self, factor: f32) -> tresult {
        let clamped = if factor.is_finite() {
            factor.clamp(0.5, 4.0)
        } else {
            return kInvalidArgument;
        };
        if let Ok(mut slot) = self.scale_factor.lock() {
            *slot = clamped;
        }
        if let Ok(mut rt) = self.runtime.lock()
            && let Some(state) = rt.as_deref_mut()
        {
            state.handle_scale_change(clamped);
        }
        kResultOk
    }
}
