use std::collections::{BTreeMap, HashMap};
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};
#[cfg(target_arch = "wasm32")]
use std::{cell::Cell, rc::Rc};

#[cfg(any(not(target_os = "ios"), test))]
use acacia_app::AppExit;
#[cfg(target_arch = "wasm32")]
use acacia_app::WebCanvasResizePolicy;
#[cfg(test)]
use acacia_app::WebRenderScaleMode;
use acacia_app::{App, CursorLockMode, FullscreenMode, PlayerConfig, ShutdownFailure, Time};
use acacia_ecs::FixedTimestep;
use acacia_gpu::device::GpuDevice;
use acacia_gpu::surface::Surface;
use acacia_gpu::{Extent3d, TextureStore};
use acacia_input::control_path::DeviceId;
use acacia_input::cursor::{CursorLockMode as InputCursorLockMode, CursorState};
use acacia_input::plugin::InputResource;
use acacia_input::provider::RawInputEvent;
#[cfg(any(not(target_arch = "wasm32"), test))]
use acacia_input::raw::touch::MAX_FINGERS;
use acacia_input::types::ActionValue;
use acacia_render::{FrameTarget, FrameTargetKind};
use acacia_window::{
    CurrentRenderWindow, WindowCommand, WindowCommands, WindowDescriptor, WindowEventKind,
    WindowEvents, WindowId as AcaciaWindowId, WindowMouseButton, WindowState, Windows,
    PRIMARY_WINDOW_ID,
};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
// `LogicalSize` feeds desktop windows and the explicit fixed-size web policy.
// Mobile lets the OS size the window to the device screen.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, MouseButton as WinitMouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::PhysicalKey;
#[cfg(target_os = "android")]
use winit::platform::android::{activity::AndroidApp, EventLoopBuilderExtAndroid};
#[cfg(target_arch = "wasm32")]
use winit::platform::web::{EventLoopExtWebSys, WindowAttributesExtWebSys, WindowExtWebSys};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId as WinitWindowId};

#[derive(Debug, thiserror::Error)]
pub enum WinitError {
    #[error("event loop failed: {0}")]
    EventLoop(#[from] winit::error::EventLoopError),
    #[error("application shutdown failed: {0}")]
    Shutdown(#[from] ShutdownFailure),
    #[error("event loop failed: {event_loop}; application shutdown also failed: {shutdown}")]
    EventLoopAndShutdown {
        #[source]
        event_loop: winit::error::EventLoopError,
        shutdown: ShutdownFailure,
    },
    #[error("failed to create window: {0}")]
    OsError(#[from] winit::error::OsError),
    #[error("GPU error: {0}")]
    Gpu(#[from] acacia_gpu::GpuError),
}

#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
enum AcaciaEvent {
    Redraw,
}

mod frame_timing;
mod input;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(test)]
use frame_timing::web_render_scale_from_values;
#[cfg(test)]
use frame_timing::{canvas_scale_factor_from_extents, physical_canvas_size};
#[cfg(any(not(target_arch = "wasm32"), test))]
use frame_timing::{native_frame_due, native_frame_interval};
pub use input::WinitInputProvider;
#[cfg(any(not(target_arch = "wasm32"), test))]
use input::{allocate_touch_slot, emit_touch_control_events, TouchKind};
use input::{is_text_input, keycode_to_control_name};
#[cfg(target_arch = "wasm32")]
use web::{set_web_runtime_error, sync_canvas_backing_metrics, WebFramePump, WebInputBridge};

fn drain_window_commands_into_scratch(
    commands: &mut WindowCommands,
    scratch: &mut Vec<WindowCommand>,
) {
    scratch.clear();
    scratch.extend(commands.queue.drain(..));
}

#[cfg(any(not(target_os = "ios"), test))]
fn requested_exit_code(app: &App) -> Option<i32> {
    app.world
        .get_resource::<AppExit>()
        .and_then(AppExit::exit_code)
}

struct AppOwner {
    app: Option<App>,
    shutdown_failure: Option<ShutdownFailure>,
    shutdown_failure_observed: bool,
}

impl AppOwner {
    fn new(app: App) -> Self {
        Self {
            app: Some(app),
            shutdown_failure: None,
            shutdown_failure_observed: false,
        }
    }

    fn shutdown(&mut self) {
        let Some(mut app) = self.app.take() else {
            return;
        };

        self.shutdown_failure = app.shutdown().err();
    }

    fn observe_shutdown_failure(&mut self) -> Option<ShutdownFailure> {
        self.shutdown();
        let failure = self.shutdown_failure.clone();
        self.shutdown_failure_observed |= failure.is_some();
        failure
    }
}

impl Deref for AppOwner {
    type Target = App;

    fn deref(&self) -> &Self::Target {
        self.app
            .as_ref()
            .expect("winit app accessed after shutdown")
    }
}

impl DerefMut for AppOwner {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.app
            .as_mut()
            .expect("winit app accessed after shutdown")
    }
}

impl Drop for AppOwner {
    fn drop(&mut self) {
        self.shutdown();
        if !self.shutdown_failure_observed {
            if let Some(failure) = &self.shutdown_failure {
                tracing::error!(%failure, "application shutdown failed");
            }
        }
    }
}

struct AcaciaApp {
    app: AppOwner,
    windows: BTreeMap<AcaciaWindowId, Arc<Window>>,
    native_window_ids: HashMap<WinitWindowId, AcaciaWindowId>,
    surfaces: BTreeMap<AcaciaWindowId, Surface<'static>>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    event_proxy: EventLoopProxy<AcaciaEvent>,
    input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
    window_command_scratch: Vec<WindowCommand>,
    #[cfg(not(target_arch = "wasm32"))]
    last_frame_start: Option<Instant>,
    /// Active when the `ACACIA_CAPTURE_*` env vars request a headless
    /// screenshot. Drives a CPU readback of the primary window's presented
    /// frame to a PNG, then exits. Native-only (the web path renders to a
    /// live canvas).
    #[cfg(not(target_arch = "wasm32"))]
    capture: Option<crate::capture::FrameCapture>,
    /// Maps each active platform touch contact id to a stable finger slot for
    /// the contact's lifetime. Native (iOS/Android) only; the web path keeps its
    /// own slot table inside the pointer-event listeners.
    #[cfg(not(target_arch = "wasm32"))]
    touch_slots: [Option<u64>; MAX_FINGERS],
    #[cfg(target_arch = "wasm32")]
    canvas: Option<web_sys::HtmlCanvasElement>,
    #[cfg(target_arch = "wasm32")]
    pending_primary_surface: Option<Surface<'static>>,
    #[cfg(target_arch = "wasm32")]
    web_input_bridge: Option<WebInputBridge>,
    #[cfg(target_arch = "wasm32")]
    web_frame_pump: Option<WebFramePump>,
    /// Armed once per `requestAnimationFrame` tick by [`WebFramePump`] and
    /// consumed at the top of [`AcaciaApp::redraw`] so a frame renders at most
    /// once even when several redraw requests collapse into the same frame.
    #[cfg(target_arch = "wasm32")]
    web_frame_gate: Rc<Cell<bool>>,
}

impl AcaciaApp {
    #[cfg(not(target_arch = "wasm32"))]
    fn new(
        app: AppOwner,
        input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
        event_proxy: EventLoopProxy<AcaciaEvent>,
    ) -> Self {
        Self {
            app,
            windows: BTreeMap::new(),
            native_window_ids: HashMap::new(),
            surfaces: BTreeMap::new(),
            event_proxy,
            input_queue,
            window_command_scratch: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            last_frame_start: None,
            #[cfg(not(target_arch = "wasm32"))]
            capture: crate::capture::FrameCapture::from_env(),
            #[cfg(not(target_arch = "wasm32"))]
            touch_slots: [None; MAX_FINGERS],
            #[cfg(target_arch = "wasm32")]
            canvas: None,
            #[cfg(target_arch = "wasm32")]
            pending_primary_surface: None,
            #[cfg(target_arch = "wasm32")]
            web_input_bridge: None,
            #[cfg(target_arch = "wasm32")]
            web_frame_pump: None,
            #[cfg(target_arch = "wasm32")]
            web_frame_gate: Rc::new(Cell::new(false)),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn new_with_canvas(
        app: AppOwner,
        input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
        canvas: web_sys::HtmlCanvasElement,
        primary_surface: Surface<'static>,
        event_proxy: EventLoopProxy<AcaciaEvent>,
    ) -> Self {
        Self {
            app,
            windows: BTreeMap::new(),
            native_window_ids: HashMap::new(),
            surfaces: BTreeMap::new(),
            event_proxy,
            input_queue,
            window_command_scratch: Vec::new(),
            canvas: Some(canvas),
            pending_primary_surface: Some(primary_surface),
            web_input_bridge: None,
            web_frame_pump: None,
            web_frame_gate: Rc::new(Cell::new(false)),
        }
    }

    fn player_config(&self) -> PlayerConfig {
        self.app
            .world
            .get_resource::<PlayerConfig>()
            .cloned()
            .unwrap_or_default()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_frame_interval(&self) -> Option<Duration> {
        let config = self.player_config();
        let vsync = self.primary_window_vsync().unwrap_or(config.vsync);
        native_frame_interval(
            config.target_frame_rate,
            vsync,
            self.primary_monitor_refresh_rate_millihertz(),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_frame_due(&self) -> bool {
        native_frame_due(
            self.last_frame_start,
            Instant::now(),
            self.native_frame_interval(),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn primary_window_vsync(&self) -> Option<bool> {
        self.app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| windows.get(PRIMARY_WINDOW_ID))
            .map(|state| state.vsync)
            .or_else(|| {
                self.app
                    .world
                    .get_resource::<WindowState>()
                    .map(|state| state.vsync)
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn primary_window_minimized(&self) -> bool {
        self.app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| windows.get(PRIMARY_WINDOW_ID))
            .map(|state| state.minimized)
            .or_else(|| {
                self.app
                    .world
                    .get_resource::<WindowState>()
                    .map(|state| state.minimized)
            })
            .unwrap_or(false)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn primary_monitor_refresh_rate_millihertz(&self) -> Option<u32> {
        self.windows
            .get(&PRIMARY_WINDOW_ID)
            .and_then(|window| window.current_monitor())
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .filter(|refresh_rate| *refresh_rate > 0)
    }

    fn push_input(&self, control_path: String, value: ActionValue) {
        let event = RawInputEvent {
            device_id: DeviceId(0),
            control_path,
            value,
        };
        self.input_queue
            .lock()
            .expect("input queue lock poisoned")
            .push(event);
    }

    fn push_committed_text_input(&self, id: AcaciaWindowId, text: &str) {
        if id != PRIMARY_WINDOW_ID || !self.window_text_input_enabled(id) || !is_text_input(text) {
            return;
        }
        self.push_input(format!("TextInput/{text}"), ActionValue::None);
    }

    fn window_text_input_enabled(&self, id: AcaciaWindowId) -> bool {
        self.app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| windows.get(id))
            .map(|state| state.text_input_enabled)
            .or_else(|| {
                (id == PRIMARY_WINDOW_ID)
                    .then(|| self.app.world.get_resource::<WindowState>())
                    .flatten()
                    .map(|state| state.text_input_enabled)
            })
            .unwrap_or(false)
    }

    fn ensure_window_resources(&mut self) {
        if self.app.world.get_resource::<WindowState>().is_none() {
            self.app.world.insert_resource(WindowState::default());
        }
        if self.app.world.get_resource::<Windows>().is_none() {
            let primary = self
                .app
                .world
                .get_resource::<WindowState>()
                .cloned()
                .unwrap_or_default();
            self.app
                .world
                .insert_resource(Windows::from_primary(primary));
        }
        if self.app.world.get_resource::<WindowEvents>().is_none() {
            self.app.world.insert_resource(WindowEvents::default());
        }
    }

    fn update_window_state(
        &mut self,
        id: AcaciaWindowId,
        mut update: impl FnMut(&mut WindowState),
    ) {
        self.ensure_window_resources();
        let primary = self
            .app
            .world
            .get_resource::<Windows>()
            .map(|windows| windows.primary)
            .unwrap_or(PRIMARY_WINDOW_ID);

        if let Some(windows) = self.app.world.get_resource_mut::<Windows>() {
            if windows.get(id).is_none() {
                windows.insert(WindowState::from_descriptor_for(
                    id,
                    &WindowDescriptor::default(),
                ));
            }
            if let Some(state) = windows.get_mut(id) {
                update(state);
            }
        }

        if id == primary {
            if self.app.world.get_resource::<WindowState>().is_none() {
                self.app.world.insert_resource(WindowState::default());
            }
            if let Some(state) = self.app.world.get_resource_mut::<WindowState>() {
                update(state);
            }
        }
    }

    fn push_window_event(&mut self, id: AcaciaWindowId, kind: WindowEventKind) {
        self.ensure_window_resources();
        if let Some(events) = self.app.world.get_resource_mut::<WindowEvents>() {
            events.push(id, kind);
        }
    }

    fn ensure_window_state_from_descriptor(
        &mut self,
        id: AcaciaWindowId,
        descriptor: &WindowDescriptor,
    ) {
        self.ensure_window_resources();
        if let Some(windows) = self.app.world.get_resource_mut::<Windows>() {
            if !windows.contains(id) {
                windows.insert(WindowState::from_descriptor_for(id, descriptor));
            }
        }
        if id == PRIMARY_WINDOW_ID && self.app.world.get_resource::<WindowState>().is_none() {
            self.app
                .world
                .insert_resource(WindowState::from_descriptor(descriptor));
        }
    }

    fn create_native_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: AcaciaWindowId,
        descriptor: &WindowDescriptor,
    ) -> bool {
        if self.windows.contains_key(&id) {
            return true;
        }

        let fullscreen = match descriptor.fullscreen {
            FullscreenMode::Borderless => Some(Fullscreen::Borderless(None)),
            _ => None,
        };
        #[cfg(target_arch = "wasm32")]
        let config = self.player_config();

        // On mobile (iOS/Android) the platform sizes the window to the device
        // screen. Requesting an explicit inner size makes winit report the
        // requested logical size scaled by the device factor (e.g. 1920x1080
        // -> 5760x3240 at 3x) instead of the real drawable, which would
        // configure the render surface and camera aspect ratio for the wrong
        // resolution and diverge from the device-space coordinates that touch
        // events arrive in. Web only requests the configured size for the
        // explicit Project policy; Browser and Manual let the page or embed own
        // canvas CSS size.
        #[cfg_attr(any(target_os = "ios", target_os = "android"), allow(unused_mut))]
        let mut attrs = Window::default_attributes()
            .with_title(descriptor.title.clone())
            .with_resizable(descriptor.resizable)
            .with_fullscreen(fullscreen);

        #[cfg(all(
            not(any(target_os = "ios", target_os = "android")),
            not(target_arch = "wasm32")
        ))]
        {
            attrs = attrs.with_inner_size(LogicalSize::new(descriptor.width, descriptor.height));
        }
        #[cfg(target_arch = "wasm32")]
        if matches!(
            config.web_canvas_resize_policy,
            WebCanvasResizePolicy::Project
        ) {
            attrs = attrs.with_inner_size(LogicalSize::new(descriptor.width, descriptor.height));
        }

        #[cfg(target_arch = "wasm32")]
        let attrs = attrs.with_canvas(self.canvas.clone()).with_append(false);

        let window = match event_loop.create_window(attrs) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                eprintln!("failed to create window: {err}");
                return false;
            }
        };

        #[cfg(target_arch = "wasm32")]
        let canvas_metrics = self
            .canvas
            .clone()
            .or_else(|| window.canvas())
            .map(|canvas| sync_canvas_backing_metrics(&canvas, &config));

        window.set_cursor_visible(descriptor.cursor_visible);
        let grab = match descriptor.cursor_grab {
            CursorLockMode::None => CursorGrabMode::None,
            CursorLockMode::Locked => CursorGrabMode::Locked,
            CursorLockMode::Confined => CursorGrabMode::Confined,
        };
        let _ = window.set_cursor_grab(grab);

        if id == PRIMARY_WINDOW_ID {
            // Make the launch window active so keyboard/click input works
            // immediately on platforms that separate hover tracking from focus.
            window.focus_window();
        }

        if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
            #[cfg(not(target_arch = "wasm32"))]
            let size = window.inner_size();
            #[cfg(target_arch = "wasm32")]
            let size = canvas_metrics
                .map(|metrics| metrics.size)
                .unwrap_or_else(|| window.inner_size());
            let extra_usage = self.surface_extra_usage(id);
            #[cfg(target_arch = "wasm32")]
            let reused_primary_surface = if id == PRIMARY_WINDOW_ID {
                if let Some(mut surface) = self.pending_primary_surface.take() {
                    surface.resize(gpu, size.width.max(1), size.height.max(1));
                    self.surfaces.insert(id, surface);
                    true
                } else {
                    false
                }
            } else {
                false
            };
            #[cfg(not(target_arch = "wasm32"))]
            let reused_primary_surface = false;
            if !reused_primary_surface {
                match Surface::new_with_usage(
                    gpu,
                    window.clone(),
                    size.width.max(1),
                    size.height.max(1),
                    extra_usage,
                ) {
                    Ok(surface) => {
                        self.surfaces.insert(id, surface);
                    }
                    Err(e) => {
                        eprintln!("failed to create surface for window {}: {e}", id.0);
                    }
                }
            };
        }

        #[cfg(not(target_arch = "wasm32"))]
        let size = window.inner_size();
        #[cfg(target_arch = "wasm32")]
        let size = canvas_metrics
            .map(|metrics| metrics.size)
            .unwrap_or_else(|| window.inner_size());
        #[cfg(not(target_arch = "wasm32"))]
        let scale_factor = window.scale_factor();
        #[cfg(target_arch = "wasm32")]
        let scale_factor = canvas_metrics
            .map(|metrics| metrics.scale_factor)
            .unwrap_or_else(|| window.scale_factor());
        self.native_window_ids.insert(window.id(), id);
        self.windows.insert(id, window);
        self.update_window_state(id, |state| {
            state.width = size.width.max(1);
            state.height = size.height.max(1);
            state.scale_factor = scale_factor;
            state.title = descriptor.title.clone();
            state.fullscreen = descriptor.fullscreen;
            state.resizable = descriptor.resizable;
            state.vsync = descriptor.vsync;
            state.cursor_visible = descriptor.cursor_visible;
            state.cursor_grab = descriptor.cursor_grab;
            state.text_input_enabled = false;
        });
        true
    }

    fn remove_native_window(&mut self, id: AcaciaWindowId) {
        self.surfaces.remove(&id);
        if let Some(window) = self.windows.remove(&id) {
            self.native_window_ids.remove(&window.id());
        }
        self.remove_window_state(id);
    }

    fn remove_window_state(&mut self, id: AcaciaWindowId) {
        if let Some(windows) = self.app.world.get_resource_mut::<Windows>() {
            windows.remove(id);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn request_web_redraw(&self) {
        if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
            window.request_redraw();
        }
    }

    /// Extra surface texture-usage flags for the active render mode. Headless
    /// frame capture reads the primary window's presented texture back to the
    /// CPU, which requires `COPY_SRC`; every other surface stays present-only.
    #[cfg(not(target_arch = "wasm32"))]
    fn surface_extra_usage(&self, id: AcaciaWindowId) -> wgpu::TextureUsages {
        if id == PRIMARY_WINDOW_ID && self.capture.is_some() {
            wgpu::TextureUsages::COPY_SRC
        } else {
            wgpu::TextureUsages::empty()
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn surface_extra_usage(&self, _id: AcaciaWindowId) -> wgpu::TextureUsages {
        wgpu::TextureUsages::empty()
    }

    /// Rebuild the render surface for an existing window if it isn't already
    /// live. `create_native_window` builds the surface alongside the window on
    /// first launch; this is the mobile re-resume path, where the platform tore
    /// the surface down (dropped in `suspended`) but kept the window. A no-op
    /// when the surface already exists or the GPU/window aren't ready yet.
    fn ensure_surface_for(&mut self, id: AcaciaWindowId) {
        if self.surfaces.contains_key(&id) {
            return;
        }
        let Some(window) = self.windows.get(&id).cloned() else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        let size = window.inner_size();
        #[cfg(target_arch = "wasm32")]
        let size = {
            let config = self.player_config();
            self.canvas
                .clone()
                .or_else(|| window.canvas())
                .map(|canvas| sync_canvas_backing_metrics(&canvas, &config).size)
                .unwrap_or_else(|| window.inner_size())
        };
        if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
            let extra_usage = self.surface_extra_usage(id);
            match Surface::new_with_usage(
                gpu,
                window.clone(),
                size.width.max(1),
                size.height.max(1),
                extra_usage,
            ) {
                Ok(surface) => {
                    self.surfaces.insert(id, surface);
                }
                Err(e) => eprintln!("failed to create surface for window {}: {e}", id.0),
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn frame_target_size(&self) -> PhysicalSize<u32> {
        self.windows
            .get(&PRIMARY_WINDOW_ID)
            .map(|window| window.inner_size())
            .unwrap_or_default()
    }

    #[cfg(target_arch = "wasm32")]
    fn frame_target_size(&self) -> PhysicalSize<u32> {
        self.canvas
            .as_ref()
            .map(|canvas| PhysicalSize::new(canvas.width().max(1), canvas.height().max(1)))
            .unwrap_or_else(|| {
                self.windows
                    .get(&PRIMARY_WINDOW_ID)
                    .map(|window| window.inner_size())
                    .unwrap_or_default()
            })
    }

    #[cfg(target_arch = "wasm32")]
    fn sync_primary_canvas_backing_size(&mut self) {
        let Some(canvas) = self.canvas.clone().or_else(|| {
            self.windows
                .get(&PRIMARY_WINDOW_ID)
                .and_then(|window| window.canvas())
        }) else {
            return;
        };
        let config = self.player_config();
        let metrics = sync_canvas_backing_metrics(&canvas, &config);
        let width = metrics.size.width.max(1);
        let height = metrics.size.height.max(1);
        let scale_factor = metrics.scale_factor;
        let current_state = self
            .app
            .world
            .get_resource::<WindowState>()
            .map(|state| (state.width, state.height, state.scale_factor));

        if current_state.is_some_and(|(current_width, current_height, current_scale)| {
            current_width == width
                && current_height == height
                && (current_scale - scale_factor).abs() <= f64::EPSILON
        }) {
            return;
        }

        self.update_window_state(PRIMARY_WINDOW_ID, |state| {
            state.width = width;
            state.height = height;
            state.scale_factor = scale_factor;
            state.minimized = false;
            state.resized = true;
        });
        if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
            if let Some(surface) = self.surfaces.get_mut(&PRIMARY_WINDOW_ID) {
                surface.resize(gpu, width, height);
            }
        }
        self.push_window_event(
            PRIMARY_WINDOW_ID,
            WindowEventKind::Resized { width, height },
        );
        self.push_window_event(PRIMARY_WINDOW_ID, WindowEventKind::Minimized(false));
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.native_frame_due() {
                return;
            }
            self.last_frame_start = Some(Instant::now());
        }

        // On web the frame pump arms `web_frame_gate` once per animation frame and
        // emits both a `request_redraw()` and a user event; either may reach
        // `redraw()`, and `about_to_wait`/input handlers queue further redraws.
        // Consume the gate so the frame's work runs at most once per rAF tick.
        #[cfg(target_arch = "wasm32")]
        {
            if !self.web_frame_gate.replace(false) {
                return;
            }
        }

        let frame_delta = if let Some(time) = self.app.world.get_resource_mut::<Time>() {
            time.update_before_schedule();
            Some(time.delta_secs())
        } else {
            None
        };
        if let (Some(dt), Some(fs)) = (
            frame_delta,
            self.app.world.get_resource_mut::<FixedTimestep>(),
        ) {
            fs.delta_secs = dt;
        }

        if let Some(ws) = self.app.world.get_resource_mut::<WindowState>() {
            ws.resized = false;
        }
        if let Some(windows) = self.app.world.get_resource_mut::<Windows>() {
            for state in windows.states.values_mut() {
                state.resized = false;
            }
        }

        self.process_window_commands(event_loop);
        self.apply_cursor_state();

        #[cfg(target_arch = "wasm32")]
        self.sync_primary_canvas_backing_size();

        let acquired_frame = if let Some(surface) = self.surfaces.get(&PRIMARY_WINDOW_ID) {
            match surface.acquire() {
                Ok(frame) => {
                    let size = self.frame_target_size();
                    let width = size.width.max(1);
                    let height = size.height.max(1);
                    if let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() {
                        let texture_handle = textures.import_external(
                            &frame.texture,
                            surface.format(),
                            Extent3d {
                                width,
                                height,
                                depth_or_array_layers: 1,
                            },
                            1,
                        );
                        self.app.world.insert_resource(FrameTarget::imported(
                            FrameTargetKind::Swapchain,
                            texture_handle,
                            width,
                            height,
                            surface.format(),
                        ));
                        self.app
                            .world
                            .insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));
                        Some((texture_handle, frame))
                    } else {
                        frame.present();
                        None
                    }
                }
                Err(err) => {
                    eprintln!("failed to acquire surface frame: {err}");
                    None
                }
            }
        } else {
            None
        };

        #[cfg(not(target_arch = "wasm32"))]
        self.app.update();

        #[cfg(target_arch = "wasm32")]
        let update_failed = if let Err(err) = self.app.update_guarded() {
            set_web_runtime_error(format!("Acacia runtime update failed: {}", err.message));
            true
        } else {
            false
        };

        if let Some((texture_handle, frame)) = acquired_frame {
            if let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() {
                let _ = textures.remove_imported(texture_handle);
            }
            self.app.world.remove_resource::<FrameTarget>();

            // Headless frame capture (native only): copy the freshly rendered
            // swapchain texture back to the CPU before presenting it, then
            // exit once the requested frame has been written.
            #[cfg(not(target_arch = "wasm32"))]
            let exit_after_capture = match (
                self.capture.as_mut(),
                self.app.world.get_resource::<GpuDevice>(),
            ) {
                (Some(capture), Some(gpu)) => capture.on_frame(gpu, &frame.texture),
                _ => false,
            };

            frame.present();

            #[cfg(not(target_arch = "wasm32"))]
            if exit_after_capture {
                event_loop.exit();
            }
        }

        #[cfg(target_arch = "wasm32")]
        if update_failed {
            event_loop.exit();
            return;
        }

        #[cfg(not(target_os = "ios"))]
        if requested_exit_code(&self.app).is_some() {
            event_loop.exit();
            return;
        }

        #[cfg(target_arch = "wasm32")]
        if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
            window.request_redraw();
        }
    }

    fn process_window_commands(&mut self, event_loop: &ActiveEventLoop) {
        let mut drained = std::mem::take(&mut self.window_command_scratch);
        {
            let Some(cmds) = self.app.world.get_resource_mut::<WindowCommands>() else {
                drained.clear();
                self.window_command_scratch = drained;
                return;
            };
            drain_window_commands_into_scratch(cmds, &mut drained);
        }

        for cmd in drained.drain(..) {
            match cmd {
                WindowCommand::Create { id, descriptor } => {
                    self.ensure_window_state_from_descriptor(id, &descriptor);
                    if !self.create_native_window(event_loop, id, &descriptor) {
                        self.remove_window_state(id);
                    }
                }
                WindowCommand::SetTitle { id, title } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_title(&title);
                    }
                    self.update_window_state(id, |state| state.title = title.clone());
                }
                WindowCommand::SetSize { id, width, height } => {
                    let width = width.max(1);
                    let height = height.max(1);
                    if let Some(window) = self.windows.get(&id) {
                        let _ = window.request_inner_size(PhysicalSize::new(width, height));
                    }
                    self.update_window_state(id, |state| {
                        state.width = width;
                        state.height = height;
                        state.resized = true;
                    });
                }
                WindowCommand::SetFullscreen { id, mode } => {
                    if let Some(window) = self.windows.get(&id) {
                        let fullscreen = match mode {
                            FullscreenMode::Windowed => None,
                            FullscreenMode::Borderless => {
                                Some(Fullscreen::Borderless(window.current_monitor()))
                            }
                            FullscreenMode::Exclusive => None,
                        };
                        window.set_fullscreen(fullscreen);
                    }
                    self.update_window_state(id, |state| state.fullscreen = mode);
                }
                WindowCommand::SetResizable { id, resizable } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_resizable(resizable);
                    }
                    self.update_window_state(id, |state| state.resizable = resizable);
                }
                WindowCommand::SetVsync { id, vsync } => {
                    if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
                        if let Some(surface) = self.surfaces.get_mut(&id) {
                            surface.set_present_mode(gpu, vsync);
                        }
                    }
                    self.update_window_state(id, |state| state.vsync = vsync);
                }
                WindowCommand::SetCursorVisible { id, visible } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_cursor_visible(visible);
                    }
                    self.update_window_state(id, |state| state.cursor_visible = visible);
                }
                WindowCommand::SetCursorGrab { id, mode } => {
                    if let Some(window) = self.windows.get(&id) {
                        let grab = match mode {
                            CursorLockMode::None => CursorGrabMode::None,
                            CursorLockMode::Locked => CursorGrabMode::Locked,
                            CursorLockMode::Confined => CursorGrabMode::Confined,
                        };
                        let _ = window.set_cursor_grab(grab);
                    }
                    self.update_window_state(id, |state| state.cursor_grab = mode);
                }
                WindowCommand::SetTextInputEnabled { id, enabled } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_ime_allowed(enabled);
                    }
                    self.update_window_state(id, |state| state.text_input_enabled = enabled);
                }
                WindowCommand::RequestClose { id } => {
                    self.update_window_state(id, |state| state.close_requested = true);
                    if id == PRIMARY_WINDOW_ID {
                        event_loop.exit();
                    } else {
                        self.remove_native_window(id);
                    }
                }
            }
        }
        self.window_command_scratch = drained;
    }

    fn apply_cursor_state(&mut self) {
        let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) else {
            return;
        };
        let window = window.clone();

        let (lock_mode, visible) = {
            let Some(cursor) = self.app.world.get_resource_mut::<CursorState>() else {
                return;
            };
            if !cursor.dirty {
                return;
            }
            cursor.dirty = false;
            (cursor.lock_mode, cursor.visible)
        };

        let grab = match lock_mode {
            InputCursorLockMode::None => CursorGrabMode::None,
            InputCursorLockMode::Locked => CursorGrabMode::Locked,
            InputCursorLockMode::Confined => CursorGrabMode::Confined,
        };
        let _ = window.set_cursor_grab(grab);
        window.set_cursor_visible(visible);

        self.update_window_state(PRIMARY_WINDOW_ID, |state| {
            state.cursor_visible = visible;
            state.cursor_grab = match lock_mode {
                InputCursorLockMode::None => CursorLockMode::None,
                InputCursorLockMode::Locked => CursorLockMode::Locked,
                InputCursorLockMode::Confined => CursorLockMode::Confined,
            };
        });
    }

    fn render_secondary_window(&mut self, id: AcaciaWindowId) {
        let Some(gpu) = self.app.world.get_resource::<GpuDevice>() else {
            return;
        };
        let Some(surface) = self.surfaces.get(&id) else {
            return;
        };

        let frame = match surface.acquire() {
            Ok(frame) => frame,
            Err(err) => {
                eprintln!("failed to acquire surface frame for window {}: {err}", id.0);
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("acacia_secondary_window_clear"),
            });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("acacia_secondary_window_clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(secondary_window_clear_color(id)),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
        }
        gpu.submit(encoder.finish());
        frame.present();
    }
}

fn secondary_window_clear_color(id: AcaciaWindowId) -> wgpu::Color {
    const COLORS: [wgpu::Color; 4] = [
        wgpu::Color {
            r: 0.05,
            g: 0.16,
            b: 0.32,
            a: 1.0,
        },
        wgpu::Color {
            r: 0.18,
            g: 0.09,
            b: 0.26,
            a: 1.0,
        },
        wgpu::Color {
            r: 0.10,
            g: 0.24,
            b: 0.18,
            a: 1.0,
        },
        wgpu::Color {
            r: 0.28,
            g: 0.20,
            b: 0.06,
            a: 1.0,
        },
    ];
    let index = id.0.saturating_sub(1) as usize % COLORS.len();
    COLORS[index]
}

impl ApplicationHandler<AcaciaEvent> for AcaciaApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.windows.contains_key(&PRIMARY_WINDOW_ID) {
            // Re-resume after a suspend (mobile): the window survives but its
            // render surface was torn down by the platform and dropped in
            // `suspended`. Recreate the surface from the same window; the rest of
            // the one-time setup below has already run. Desktop never re-enters
            // here — `resumed` fires once at launch.
            self.ensure_surface_for(PRIMARY_WINDOW_ID);
            self.update_window_state(PRIMARY_WINDOW_ID, |state| {
                state.focused = true;
                state.resized = true;
            });
            if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
                window.request_redraw();
            }
            return;
        }

        let config = self.player_config();
        let title = self
            .app
            .world
            .get_resource::<WindowState>()
            .map(|state| state.title.clone())
            .unwrap_or_else(|| "Acacia".to_string());
        let descriptor = WindowDescriptor {
            title,
            width: config.default_width,
            height: config.default_height,
            resizable: config.resizable,
            fullscreen: config.fullscreen_mode,
            vsync: config.vsync,
            cursor_visible: config.default_cursor_visible,
            cursor_grab: config.default_cursor_lock_mode,
        };

        self.ensure_window_state_from_descriptor(PRIMARY_WINDOW_ID, &descriptor);
        if !self.create_native_window(event_loop, PRIMARY_WINDOW_ID, &descriptor) {
            event_loop.exit();
        }

        // Install the browser input bridge and rAF frame pump against the
        // freshly-created primary window/canvas. The native window factory above
        // keeps `self.canvas` populated (clone, not take), so the listeners and
        // frame-target sizing can keep reading it.
        #[cfg(target_arch = "wasm32")]
        if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID).cloned() {
            if let Some(canvas) = self.canvas.clone() {
                self.web_input_bridge = Some(WebInputBridge::install(
                    &canvas,
                    self.input_queue.clone(),
                    window.clone(),
                ));
            }
            self.web_frame_pump = Some(WebFramePump::start(
                window.clone(),
                self.event_proxy.clone(),
                self.web_frame_gate.clone(),
            ));
            window.request_redraw();
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // Mobile: the platform invalidates the render surface when the app is
        // backgrounded, and presenting to it afterward is undefined. Drop it so
        // the no-surface branch of `redraw` runs harmlessly until `resumed`
        // rebuilds it from the same window. Never delivered on desktop.
        self.surfaces.remove(&PRIMARY_WINDOW_ID);
        self.update_window_state(PRIMARY_WINDOW_ID, |state| state.focused = false);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WinitWindowId,
        event: WindowEvent,
    ) {
        let Some(id) = self.native_window_ids.get(&window_id).copied() else {
            return;
        };

        match event {
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                #[cfg(target_arch = "wasm32")]
                let (size, scale_factor) = {
                    let config = self.player_config();
                    self.canvas
                        .clone()
                        .or_else(|| self.windows.get(&id).and_then(|window| window.canvas()))
                        .map(|canvas| {
                            let metrics = sync_canvas_backing_metrics(&canvas, &config);
                            (metrics.size, metrics.scale_factor)
                        })
                        .unwrap_or_else(|| {
                            let scale = self
                                .windows
                                .get(&id)
                                .map(|window| window.scale_factor())
                                .unwrap_or(1.0);
                            (size, scale)
                        })
                };

                self.update_window_state(id, |ws| {
                    ws.width = size.width;
                    ws.height = size.height;
                    #[cfg(target_arch = "wasm32")]
                    {
                        ws.scale_factor = scale_factor;
                    }
                    ws.minimized = false;
                    ws.resized = true;
                });
                if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
                    if let Some(surface) = self.surfaces.get_mut(&id) {
                        surface.resize(gpu, size.width, size.height);
                    }
                }
                self.push_window_event(
                    id,
                    WindowEventKind::Resized {
                        width: size.width,
                        height: size.height,
                    },
                );
                self.push_window_event(id, WindowEventKind::Minimized(false));
            }

            WindowEvent::Resized(_) => {
                self.update_window_state(id, |ws| {
                    ws.minimized = true;
                    ws.resized = true;
                });
                self.push_window_event(id, WindowEventKind::Minimized(true));
            }

            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                #[cfg(not(target_arch = "wasm32"))]
                let size = self
                    .windows
                    .get(&id)
                    .map(|window| window.inner_size())
                    .unwrap_or_else(|| PhysicalSize::new(1, 1));
                #[cfg(target_arch = "wasm32")]
                let (size, scale_factor) = {
                    let config = self.player_config();
                    self.canvas
                        .clone()
                        .or_else(|| self.windows.get(&id).and_then(|window| window.canvas()))
                        .map(|canvas| {
                            let metrics = sync_canvas_backing_metrics(&canvas, &config);
                            (metrics.size, metrics.scale_factor)
                        })
                        .or_else(|| {
                            self.windows
                                .get(&id)
                                .map(|window| (window.inner_size(), scale_factor))
                        })
                        .unwrap_or_else(|| (PhysicalSize::new(1, 1), scale_factor))
                };

                self.update_window_state(id, |ws| {
                    ws.width = size.width.max(1);
                    ws.height = size.height.max(1);
                    ws.scale_factor = scale_factor;
                    ws.minimized = false;
                    ws.resized = true;
                });
                self.push_window_event(
                    id,
                    WindowEventKind::Resized {
                        width: size.width.max(1),
                        height: size.height.max(1),
                    },
                );
            }

            WindowEvent::CloseRequested => {
                self.update_window_state(id, |ws| {
                    ws.close_requested = true;
                });
                self.push_window_event(id, WindowEventKind::CloseRequested);
                if id == PRIMARY_WINDOW_ID {
                    event_loop.exit();
                } else {
                    self.remove_native_window(id);
                }
            }

            WindowEvent::Focused(focused) => {
                self.update_window_state(id, |ws| {
                    ws.focused = focused;
                });
                self.push_window_event(id, WindowEventKind::Focused(focused));
            }

            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    if let Some(text) = event.text.as_ref() {
                        self.push_committed_text_input(id, text.as_str());
                    }
                }
                if let PhysicalKey::Code(key_code) = event.physical_key {
                    let name = keycode_to_control_name(key_code);
                    if name != "Unknown" {
                        let control_path = format!("Keyboard/{name}");
                        let pressed = event.state == ElementState::Pressed;
                        self.push_window_event(
                            id,
                            WindowEventKind::KeyboardInput {
                                control_path: control_path.clone(),
                                pressed,
                            },
                        );
                        if id == PRIMARY_WINDOW_ID {
                            self.push_input(control_path, ActionValue::Bool(pressed));
                        }
                        #[cfg(target_arch = "wasm32")]
                        self.request_web_redraw();
                    }
                }
            }

            WindowEvent::Ime(Ime::Commit(text)) => {
                self.push_committed_text_input(id, &text);
            }

            WindowEvent::MouseInput { button, state, .. } => {
                let pressed = state == ElementState::Pressed;
                let window_button = match button {
                    WinitMouseButton::Left => WindowMouseButton::Left,
                    WinitMouseButton::Right => WindowMouseButton::Right,
                    WinitMouseButton::Middle => WindowMouseButton::Middle,
                    _ => WindowMouseButton::Other,
                };
                self.push_window_event(
                    id,
                    WindowEventKind::MouseInput {
                        button: window_button,
                        pressed,
                    },
                );
                if id == PRIMARY_WINDOW_ID {
                    let name = match button {
                        WinitMouseButton::Left => "LeftButton",
                        WinitMouseButton::Right => "RightButton",
                        WinitMouseButton::Middle => "MiddleButton",
                        _ => return,
                    };
                    self.push_input(format!("Mouse/{name}"), ActionValue::Bool(pressed));
                }
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            WindowEvent::CursorMoved { position, .. } => {
                let x = position.x as f32;
                let y = position.y as f32;
                self.push_window_event(id, WindowEventKind::CursorMoved { x, y });
                if id == PRIMARY_WINDOW_ID {
                    self.push_input("Mouse/Position".to_string(), ActionValue::Vector2([x, y]));
                }
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            WindowEvent::MouseWheel { delta, .. } => {
                let (delta_x, delta_y) = match delta {
                    winit::event::MouseScrollDelta::LineDelta(x, y) => (x, y),
                    winit::event::MouseScrollDelta::PixelDelta(pos) => (pos.x as f32, pos.y as f32),
                };
                self.push_window_event(id, WindowEventKind::MouseWheel { delta_x, delta_y });
                if id == PRIMARY_WINDOW_ID {
                    self.push_input(
                        "Mouse/ScrollWheel".to_string(),
                        ActionValue::Vector2([delta_x, delta_y]),
                    );
                }
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            // Native touch (iOS/Android). The web build routes touch through the
            // canvas pointer listeners in `WebInputBridge` instead, so this arm
            // is compiled out there to avoid double-reporting the same contact.
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::Touch(touch) => {
                let kind = match touch.phase {
                    winit::event::TouchPhase::Started => TouchKind::Began,
                    winit::event::TouchPhase::Moved => TouchKind::Moved,
                    winit::event::TouchPhase::Ended => TouchKind::Ended,
                    winit::event::TouchPhase::Cancelled => TouchKind::Canceled,
                };
                let Some(slot) =
                    allocate_touch_slot(&mut self.touch_slots, touch.id, kind == TouchKind::Began)
                else {
                    return;
                };
                let position = [touch.location.x as f32, touch.location.y as f32];
                let pressure = touch.force.map(|force| force.normalized() as f32);
                emit_touch_control_events(slot, kind, position, pressure, |control_path, value| {
                    self.push_input(control_path.to_string(), value);
                });
                if kind.is_terminal() {
                    self.touch_slots[slot] = None;
                }
            }

            WindowEvent::RedrawRequested if id == PRIMARY_WINDOW_ID => {
                self.redraw(event_loop);
            }

            WindowEvent::RedrawRequested => {
                self.render_secondary_window(id);
            }

            _ => {}
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AcaciaEvent) {
        match event {
            AcaciaEvent::Redraw => self.redraw(event_loop),
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.primary_window_minimized() {
                _event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
                return;
            }

            if let Some(target) = self.native_frame_interval() {
                if let Some(last_frame_start) = self.last_frame_start {
                    let elapsed = last_frame_start.elapsed();
                    if elapsed < target {
                        _event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                            Instant::now() + (target - elapsed),
                        ));
                        return;
                    }
                }
                _event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            } else {
                _event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
            }
        }

        for window in self.windows.values() {
            window.request_redraw();
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.app.shutdown();

        #[cfg(target_arch = "wasm32")]
        if let Some(failure) = self.app.observe_shutdown_failure() {
            set_web_runtime_error(format!("Acacia application shutdown failed: {failure}"));
        }
    }
}

fn finish_event_loop_run(
    app: &mut AppOwner,
    event_loop_result: Result<(), winit::error::EventLoopError>,
) -> Result<(), WinitError> {
    let shutdown_failure = app.observe_shutdown_failure();

    match (event_loop_result, shutdown_failure) {
        (Ok(()), None) => Ok(()),
        (Ok(()), Some(shutdown)) => Err(WinitError::Shutdown(shutdown)),
        (Err(event_loop), None) => Err(WinitError::EventLoop(event_loop)),
        (Err(event_loop), Some(shutdown)) => Err(WinitError::EventLoopAndShutdown {
            event_loop,
            shutdown,
        }),
    }
}

/// Runs the winit event loop. Takes ownership of the App.
#[cfg(not(target_arch = "wasm32"))]
pub fn run(app: App) -> Result<(), WinitError> {
    let mut app = AppOwner::new(app);
    let event_loop = match EventLoop::<AcaciaEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(event_loop) => return finish_event_loop_run(&mut app, Err(event_loop)),
    };
    run_with_event_loop(app, event_loop)
}

#[cfg(target_arch = "wasm32")]
pub fn run_web(
    app: App,
    canvas: web_sys::HtmlCanvasElement,
    primary_surface: Surface<'static>,
) -> Result<(), WinitError> {
    let mut app = AppOwner::new(app);
    let event_loop = match EventLoop::<AcaciaEvent>::with_user_event().build() {
        Ok(event_loop) => event_loop,
        Err(event_loop) => return finish_event_loop_run(&mut app, Err(event_loop)),
    };
    run_with_event_loop_and_canvas(app, event_loop, canvas, primary_surface)
}

#[cfg(target_os = "android")]
pub fn run_android(app: App, android_app: AndroidApp) -> Result<(), WinitError> {
    let mut app = AppOwner::new(app);
    let event_loop = match EventLoop::<AcaciaEvent>::with_user_event()
        .with_android_app(android_app)
        .build()
    {
        Ok(event_loop) => event_loop,
        Err(event_loop) => return finish_event_loop_run(&mut app, Err(event_loop)),
    };
    run_with_event_loop(app, event_loop)
}

/// Name of the asset-extraction manifest emitted into the APK `assets/` root by
/// the bundler. Must match `acacia-cli`'s `ANDROID_ASSET_MANIFEST`.
#[cfg(target_os = "android")]
const ANDROID_ASSET_MANIFEST: &str = "acacia_asset_manifest.txt";

/// Extract the APK-bundled assets listed in the generated manifest into the
/// app's internal storage, then point `ACACIA_DATA_DIR` at the extracted
/// `data` directory so the runtime's data discovery and managed-script loading
/// resolve exactly as they do on desktop.
///
/// `AAssetManager` cannot recursively enumerate asset directories, so the
/// bundler writes an explicit file list (`acacia_asset_manifest.txt`) that we
/// replay here. Returns the extracted data directory, or `None` when there is
/// no internal storage path or no manifest (e.g. an assetless project).
#[cfg(target_os = "android")]
pub fn prepare_android_assets(android_app: &AndroidApp) -> Option<std::path::PathBuf> {
    use std::ffi::CString;

    let base = android_app.internal_data_path()?;
    let manager = android_app.asset_manager();

    let manifest_cstr = CString::new(ANDROID_ASSET_MANIFEST).ok()?;
    let manifest = {
        let mut asset = manager.open(&manifest_cstr)?;
        match asset.buffer() {
            Ok(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Err(err) => {
                tracing::error!("failed to read Android asset manifest: {err}");
                return None;
            }
        }
    };

    let mut extracted = 0usize;
    for rel in manifest
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let Ok(rel_cstr) = CString::new(rel) else {
            continue;
        };
        let Some(mut asset) = manager.open(&rel_cstr) else {
            tracing::warn!("Android asset listed in manifest but missing from APK: {rel}");
            continue;
        };
        let bytes = match asset.buffer() {
            Ok(bytes) => bytes,
            Err(err) => {
                tracing::warn!("failed to read Android asset {rel}: {err}");
                continue;
            }
        };
        let dest = base.join(rel);
        if let Some(parent) = dest.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                tracing::warn!("failed to create directory for Android asset {rel}: {err}");
                continue;
            }
        }
        if let Err(err) = std::fs::write(&dest, bytes) {
            tracing::warn!("failed to write Android asset {rel}: {err}");
            continue;
        }
        extracted += 1;
    }

    tracing::info!(
        "extracted {extracted} Android asset(s) into {}",
        base.display()
    );

    let data_dir = base.join("data");
    std::env::set_var("ACACIA_DATA_DIR", &data_dir);
    Some(data_dir)
}

fn prepare_app(app: &mut App) -> Arc<Mutex<Vec<RawInputEvent>>> {
    let input_queue = Arc::new(Mutex::new(Vec::<RawInputEvent>::new()));

    if let Some(input) = app.world.get_resource_mut::<InputResource>() {
        // Add — don't replace — so the gamepad provider that `InputPlugin`
        // registered (gilrs, on by default) survives. `set_provider` clears the
        // whole registry, which silently dropped controller support.
        input.add_provider(Box::new(WinitInputProvider::new(input_queue.clone())));
    }

    app.schedule.initialize(&mut app.world);

    input_queue
}

#[cfg(not(target_arch = "wasm32"))]
fn run_with_event_loop(
    mut app: AppOwner,
    event_loop: EventLoop<AcaciaEvent>,
) -> Result<(), WinitError> {
    let input_queue = prepare_app(&mut app);
    let event_proxy = event_loop.create_proxy();
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);

    let mut acacia_app = AcaciaApp::new(app, input_queue, event_proxy);
    let event_loop_result = event_loop.run_app(&mut acacia_app);
    finish_event_loop_run(&mut acacia_app.app, event_loop_result)
}

#[cfg(target_arch = "wasm32")]
fn run_with_event_loop_and_canvas(
    mut app: AppOwner,
    event_loop: EventLoop<AcaciaEvent>,
    canvas: web_sys::HtmlCanvasElement,
    primary_surface: Surface<'static>,
) -> Result<(), WinitError> {
    let input_queue = prepare_app(&mut app);
    let event_proxy = event_loop.create_proxy();
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);

    let acacia_app =
        AcaciaApp::new_with_canvas(app, input_queue, canvas, primary_surface, event_proxy);
    event_loop.spawn_app(acacia_app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_input::control_path::DeviceId;
    use acacia_input::provider::{DeviceInfo, InputProvider};

    #[test]
    fn requested_exit_code_observes_the_first_published_request() {
        let mut app = App::new();
        let exit = AppExit::default();
        app.add_resource(exit.clone());

        assert_eq!(requested_exit_code(&app), None);
        exit.request_with_code(23);
        exit.request_with_code(-17);

        assert_eq!(requested_exit_code(&app), Some(23));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn app_owner_runs_shutdown_once_when_dropped() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hook_calls = calls.clone();
        let mut app = App::new();
        app.add_shutdown_hook("count shutdown", move |_| {
            hook_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });

        drop(AppOwner::new(app));

        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn app_owner_runs_shutdown_during_unwind() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hook_calls = calls.clone();
        let mut app = App::new();
        app.add_shutdown_hook("count unwind shutdown", move |_| {
            hook_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });

        let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _app = AppOwner::new(app);
            panic!("native event loop failed");
        }));

        assert!(unwind.is_err());
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn app_owner_drop_does_not_propagate_shutdown_hook_panic() {
        let mut app = App::new();
        app.add_shutdown_hook("panicking shutdown", |_| panic!("shutdown failed"));

        let drop_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            drop(AppOwner::new(app));
        }));

        assert!(drop_result.is_ok());
    }

    #[test]
    fn app_owner_caches_and_observes_shutdown_failure() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hook_calls = calls.clone();
        let mut app = App::new();
        app.add_shutdown_hook("failing shutdown", move |_| {
            hook_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err("shutdown failed".to_owned())
        });
        let mut owner = AppOwner::new(app);

        owner.shutdown();
        owner.shutdown();
        let first = owner
            .observe_shutdown_failure()
            .expect("shutdown should fail");
        let second = owner
            .observe_shutdown_failure()
            .expect("cached shutdown failure should remain observable");

        assert_eq!(first, second);
        assert_eq!(first.len(), 1);
        assert_eq!(first.failures()[0].name(), "failing shutdown");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn event_loop_completion_returns_shutdown_failure() {
        let mut app = App::new();
        app.add_shutdown_hook("failing shutdown", |_| Err("shutdown failed".to_owned()));
        let mut owner = AppOwner::new(app);

        let error = finish_event_loop_run(&mut owner, Ok(())).expect_err("shutdown should fail");

        let WinitError::Shutdown(failure) = error else {
            panic!("expected shutdown error");
        };
        assert_eq!(failure.failures()[0].name(), "failing shutdown");
    }

    #[test]
    fn event_loop_failure_combines_with_shutdown_failure() {
        let mut app = App::new();
        app.add_shutdown_hook("failing shutdown", |_| Err("shutdown failed".to_owned()));
        let mut owner = AppOwner::new(app);

        let error = finish_event_loop_run(
            &mut owner,
            Err(winit::error::EventLoopError::RecreationAttempt),
        )
        .expect_err("both operations should fail");

        let WinitError::EventLoopAndShutdown {
            event_loop,
            shutdown,
        } = error
        else {
            panic!("expected combined event-loop and shutdown error");
        };
        assert!(matches!(
            event_loop,
            winit::error::EventLoopError::RecreationAttempt
        ));
        assert_eq!(shutdown.failures()[0].name(), "failing shutdown");
    }

    fn paths(events: &[(String, ActionValue)]) -> Vec<&str> {
        events.iter().map(|(p, _)| p.as_str()).collect()
    }

    fn collect_touch_control_events(
        slot: usize,
        kind: TouchKind,
        position: [f32; 2],
        pressure: Option<f32>,
    ) -> Vec<(String, ActionValue)> {
        let mut events = Vec::with_capacity(3);
        emit_touch_control_events(slot, kind, position, pressure, |path, value| {
            events.push((path.to_string(), value));
        });
        events
    }

    #[test]
    fn touch_phase_codes_match_input_plugin_decoding() {
        // The input plugin decodes 1=Began, 2=Moved, 4=Ended, 5=Canceled.
        assert_eq!(TouchKind::Began.phase_code(), 1.0);
        assert_eq!(TouchKind::Moved.phase_code(), 2.0);
        assert_eq!(TouchKind::Ended.phase_code(), 4.0);
        assert_eq!(TouchKind::Canceled.phase_code(), 5.0);
    }

    #[test]
    fn began_reports_position_pressure_and_phase() {
        let events = collect_touch_control_events(0, TouchKind::Began, [12.0, 34.0], Some(0.5));
        assert_eq!(
            paths(&events),
            [
                "TouchScreen/Finger0/Position",
                "TouchScreen/Finger0/Pressure",
                "TouchScreen/Finger0/Phase",
            ]
        );
        assert!(matches!(events[0].1, ActionValue::Vector2([12.0, 34.0])));
        assert!(matches!(events[1].1, ActionValue::Axis(0.5)));
        assert!(matches!(events[2].1, ActionValue::Axis(1.0)));
    }

    #[test]
    fn moved_without_force_skips_pressure() {
        let events = collect_touch_control_events(3, TouchKind::Moved, [1.0, 2.0], None);
        assert_eq!(
            paths(&events),
            ["TouchScreen/Finger3/Position", "TouchScreen/Finger3/Phase"]
        );
        assert!(matches!(events[1].1, ActionValue::Axis(2.0)));
    }

    #[test]
    fn canceled_reports_phase_only() {
        // A canceled contact's location is meaningless, so only the phase is
        // reported; the engine retires the finger on the next frame.
        let events = collect_touch_control_events(1, TouchKind::Canceled, [9.0, 9.0], Some(1.0));
        assert_eq!(paths(&events), ["TouchScreen/Finger1/Phase"]);
        assert!(matches!(events[0].1, ActionValue::Axis(5.0)));
    }

    #[test]
    fn slot_assignment_is_stable_across_a_contact_lifetime() {
        let mut slots: [Option<u64>; MAX_FINGERS] = [None; MAX_FINGERS];
        // A new contact claims slot 0 and keeps it for moves/release lookups.
        assert_eq!(allocate_touch_slot(&mut slots, 7, true), Some(0));
        assert_eq!(allocate_touch_slot(&mut slots, 7, false), Some(0));
        // A second simultaneous contact takes the next free slot.
        assert_eq!(allocate_touch_slot(&mut slots, 9, true), Some(1));
        // Freeing slot 0 lets the lowest-index slot be reused by a later contact.
        slots[0] = None;
        assert_eq!(allocate_touch_slot(&mut slots, 42, true), Some(0));
    }

    #[test]
    fn untracked_contact_without_allocation_is_dropped() {
        let mut slots: [Option<u64>; MAX_FINGERS] = [None; MAX_FINGERS];
        // A move/release for a contact we never saw begin must not allocate.
        assert_eq!(allocate_touch_slot(&mut slots, 5, false), None);
        assert!(slots.iter().all(Option::is_none));
    }

    #[test]
    fn slot_table_exhaustion_drops_extra_contacts() {
        let mut slots: [Option<u64>; MAX_FINGERS] = [None; MAX_FINGERS];
        for id in 0..MAX_FINGERS as u64 {
            assert!(allocate_touch_slot(&mut slots, id, true).is_some());
        }
        // No free slot remains for an 11th simultaneous contact.
        assert_eq!(allocate_touch_slot(&mut slots, 999, true), None);
    }

    #[test]
    fn window_command_drain_reuses_scratch_capacity() {
        let mut commands = WindowCommands::default();
        commands.set_title("first");
        commands.set_size(640, 360);

        let mut scratch = Vec::with_capacity(8);
        let initial_capacity = scratch.capacity();
        drain_window_commands_into_scratch(&mut commands, &mut scratch);

        assert_eq!(commands.queue.len(), 0);
        assert_eq!(scratch.len(), 2);
        assert!(scratch.capacity() >= initial_capacity);

        scratch.drain(..).for_each(drop);
        commands.set_vsync(false);
        drain_window_commands_into_scratch(&mut commands, &mut scratch);

        assert_eq!(commands.queue.len(), 0);
        assert_eq!(scratch.len(), 1);
        assert!(scratch.capacity() >= initial_capacity);
    }

    #[test]
    fn web_canvas_backing_size_tracks_css_rect_and_render_scale() {
        let size = physical_canvas_size(591.0, 754.0, 2.0);
        assert_eq!(size, PhysicalSize::new(1182, 1508));
        assert_ne!(
            size,
            PhysicalSize::new(300, 150),
            "web redraw must not keep the browser canvas default backing size"
        );
    }

    #[test]
    fn web_canvas_scale_factor_tracks_backing_to_css_rect() {
        assert_eq!(
            canvas_scale_factor_from_extents(Some(1280.0), Some(720.0), 2560, 1440),
            Some(2.0)
        );
    }

    #[test]
    fn web_canvas_scale_factor_uses_available_axis() {
        assert_eq!(
            canvas_scale_factor_from_extents(Some(640.0), None, 960, 720),
            Some(1.5)
        );
        assert_eq!(
            canvas_scale_factor_from_extents(None, Some(480.0), 960, 720),
            Some(1.5)
        );
    }

    #[test]
    fn web_render_scale_policy_uses_dpr_fixed_or_cap() {
        assert_eq!(
            web_render_scale_from_values(WebRenderScaleMode::DevicePixelRatio, 1.0, 1.5, 2.0),
            2.0
        );
        assert_eq!(
            web_render_scale_from_values(WebRenderScaleMode::Fixed, 1.25, 3.0, 2.0),
            1.25
        );
        assert_eq!(
            web_render_scale_from_values(WebRenderScaleMode::Capped, 1.0, 1.5, 2.0),
            1.5
        );
    }

    #[test]
    fn native_frame_interval_positive_target_wins() {
        assert_eq!(
            native_frame_interval(120, true, Some(144_000)),
            Some(Duration::from_secs_f64(1.0 / 120.0))
        );
        assert_eq!(
            native_frame_interval(30, false, None),
            Some(Duration::from_secs_f64(1.0 / 30.0))
        );
    }

    #[test]
    fn native_frame_interval_does_not_manual_limit_vsync() {
        assert_eq!(native_frame_interval(-1, true, Some(144_000)), None);
        assert_eq!(native_frame_interval(0, true, Some(120_000)), None);
    }

    #[test]
    fn native_frame_interval_does_not_fallback_limit_vsync() {
        assert_eq!(native_frame_interval(-1, true, None), None);
        assert_eq!(native_frame_interval(0, true, None), None);
    }

    #[test]
    fn native_frame_interval_uncaps_only_when_vsync_is_disabled() {
        assert_eq!(native_frame_interval(-1, false, Some(60_000)), None);
        assert_eq!(native_frame_interval(0, false, None), None);
    }

    #[test]
    fn native_frame_due_allows_first_or_uncapped_frame() {
        let now = Instant::now();
        assert!(native_frame_due(
            None,
            now,
            Some(Duration::from_secs_f64(1.0 / 60.0))
        ));
        assert!(native_frame_due(Some(now), now, None));
    }

    #[test]
    fn native_frame_due_throttles_duplicate_redraws() {
        let start = Instant::now();
        let interval = Some(Duration::from_secs_f64(1.0 / 60.0));
        assert!(!native_frame_due(
            Some(start),
            start + Duration::from_millis(8),
            interval
        ));
        assert!(native_frame_due(
            Some(start),
            start + Duration::from_millis(17),
            interval
        ));
    }

    #[test]
    fn adding_winit_provider_preserves_existing_gamepad_provider() {
        // Regression guard for the runner wiring: `prepare_app` must *add* the
        // winit provider, not replace the registry, or the gamepad provider that
        // `InputPlugin` registered (gilrs) is silently dropped.
        use acacia_input::provider::MockProvider;
        use acacia_input::InputProviderRegistry;

        let mut registry = InputProviderRegistry::new();
        let pad = DeviceInfo {
            id: DeviceId(50),
            device_type: "Gamepad",
            name: "Pad".to_string(),
            controls: vec![],
        };
        registry.add(Box::new(MockProvider::with_devices(vec![pad])));

        let queue = Arc::new(Mutex::new(Vec::new()));
        registry.add(Box::new(WinitInputProvider::new(queue)));

        // `poll` refreshes the aggregated device list across providers.
        let mut events = Vec::new();
        registry.poll(&mut events);
        let types: Vec<&str> = registry.devices().iter().map(|d| d.device_type).collect();
        assert!(types.contains(&"Gamepad"), "gamepad provider was dropped");
        assert!(types.contains(&"Keyboard"));
        assert!(types.contains(&"Mouse"));
    }
}
