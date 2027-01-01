use std::sync::Arc;

use acacia_app::ColorSpace;
#[cfg(target_arch = "wasm32")]
use acacia_app::WebCanvasResizePolicy;
use acacia_core::CursorLockMode;
use acacia_core::WindowId as AcaciaWindowId;
use acacia_gpu::device::GpuDevice;
use acacia_gpu::surface::{Surface, SurfaceAlpha};
use acacia_rhi::TextureUsages;
use acacia_window::{
    PRIMARY_WINDOW_ID, WindowAccessibility, WindowDescriptor, WindowInputFrames, WindowPreparation, WindowTheme,
    Windows,
};
#[cfg(target_arch = "wasm32")]
use acacia_window::{WindowEventKind, WindowState};
#[cfg(target_arch = "wasm32")]
use winit::dpi::LogicalSize;
#[cfg(all(not(any(target_os = "ios", target_os = "android")), not(target_arch = "wasm32")))]
use winit::dpi::PhysicalPosition;
use winit::dpi::PhysicalSize;
use winit::event_loop::ActiveEventLoop;
#[cfg(target_arch = "wasm32")]
use winit::platform::web::{WindowAttributesExtWebSys, WindowExtWebSys};
use winit::window::{Theme, Window, WindowLevel};

use super::app_state::sync_application_focus;
#[cfg(target_os = "ios")]
use super::ios_scene;
#[cfg(not(target_arch = "wasm32"))]
use super::native_surface_size;
use super::pointer::initialize_pointer;
#[cfg(target_arch = "wasm32")]
use super::web::sync_canvas_backing_metrics;
use super::{AcaciaApp, monitor};

pub(super) fn winit_theme(theme: WindowTheme) -> Option<Theme> {
    match theme {
        WindowTheme::System => None,
        WindowTheme::Light => Some(Theme::Light),
        WindowTheme::Dark => Some(Theme::Dark),
    }
}

pub(super) fn from_winit_theme(theme: Theme) -> WindowTheme {
    match theme {
        Theme::Light => WindowTheme::Light,
        Theme::Dark => WindowTheme::Dark,
    }
}

pub(super) fn resolved_window_theme(window: &Window, requested: WindowTheme) -> WindowTheme {
    match requested {
        WindowTheme::System => window.theme().map(from_winit_theme).unwrap_or(WindowTheme::System),
        explicit => explicit,
    }
}

impl AcaciaApp {
    pub(super) fn create_native_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: AcaciaWindowId,
        descriptor: &WindowDescriptor,
    ) -> bool {
        if self.windows.contains_key(&id) {
            return true;
        }
        if let Err(error) =
            acacia_window::engine::validate_window_descriptor_pointer(descriptor, crate::pointer::capabilities())
        {
            tracing::error!(window = id.value(), %error, "unsupported window configuration");
            return false;
        }

        let fullscreen = self.opening_fullscreen(event_loop, descriptor.mode);
        #[cfg(target_arch = "wasm32")]
        let config = self.player_config();

        // On mobile (iOS/Android) the platform sizes the window to the device
        // screen. Requesting an explicit inner size makes winit report the
        // requested size instead of the real drawable, which would configure
        // the render surface and camera aspect ratio for the wrong resolution
        // and diverge from the device-space coordinates that touch events
        // arrive in. A desktop window opens at its descriptor's size in
        // physical pixels. Web only requests the configured size, in CSS
        // pixels, for the explicit Project policy; Browser and Manual let the
        // page or embed own canvas CSS size.
        #[cfg_attr(any(target_os = "ios", target_os = "android"), allow(unused_mut))]
        let mut attrs = Window::default_attributes()
            .with_title(descriptor.title.clone())
            .with_resizable(descriptor.resizable)
            .with_transparent(descriptor.transparent)
            .with_decorations(descriptor.decorations)
            .with_window_level(if descriptor.always_on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            })
            .with_fullscreen(fullscreen.clone())
            .with_theme(winit_theme(descriptor.theme));

        #[cfg(target_os = "macos")]
        if descriptor.theme == WindowTheme::Dark {
            self.apply_macos_dark_appearance();
        }

        #[cfg(all(not(any(target_os = "ios", target_os = "android")), not(target_arch = "wasm32")))]
        {
            attrs = if descriptor.fit_primary_monitor {
                match event_loop.primary_monitor() {
                    Some(monitor) => attrs.with_position(monitor.position()).with_inner_size(monitor.size()),
                    _ => attrs.with_inner_size(opening_size(descriptor)),
                }
            } else {
                // A window whose state already names a desktop origin opens there.
                let origin = self
                    .app
                    .world
                    .get_resource::<Windows>()
                    .and_then(|windows| windows.get(id)?.desktop_origin);
                let attrs = attrs.with_inner_size(opening_size(descriptor));
                match origin {
                    Some([x, y]) => attrs.with_position(PhysicalPosition::new(x, y)),
                    None => attrs,
                }
            };
        }
        #[cfg(target_arch = "wasm32")]
        if matches!(config.web_canvas_resize_policy, WebCanvasResizePolicy::Project) {
            attrs = attrs.with_inner_size(LogicalSize::new(descriptor.size.width, descriptor.size.height));
        }

        // AccessKit attaches to a window before it is first shown, and refuses
        // one that is already visible, so a desktop window is created hidden.
        // A secondary stays hidden until its first content frame is presented.
        #[cfg(all(not(any(target_os = "ios", target_os = "android")), not(target_arch = "wasm32")))]
        {
            attrs = attrs.with_visible(false);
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

        // Native defaults need no setters. In particular, touch-only backends
        // reject even attempts to release an already-unlocked cursor.
        let applied_grab = match initialize_pointer(&window, descriptor) {
            Ok(mode) => mode,
            Err(error) => {
                tracing::error!(window = id.value(), %error, "failed to configure window pointer");
                return false;
            }
        };

        #[cfg(target_os = "ios")]
        if let Err(error) = ios_scene::attach_window(&window, id == PRIMARY_WINDOW_ID) {
            tracing::error!(%error, "failed to attach window to UIKit scene");
            return false;
        }

        #[cfg(target_arch = "wasm32")]
        let canvas_metrics = self
            .canvas
            .clone()
            .or_else(|| window.canvas())
            .map(|canvas| sync_canvas_backing_metrics(&canvas, &config));

        #[cfg(all(not(any(target_os = "ios", target_os = "android")), not(target_arch = "wasm32")))]
        {
            #[cfg(feature = "accessibility")]
            self.accessibility.insert(
                id,
                accesskit_winit::Adapter::with_event_loop_proxy(event_loop, &window, self.event_proxy().clone()),
            );
            let deferred = id != PRIMARY_WINDOW_ID
                || self
                    .app
                    .world
                    .get_resource::<WindowPreparation>()
                    .is_some_and(|pending| pending.contains(id));
            if !deferred {
                window.set_visible(true);
            }
        }

        #[cfg(not(target_os = "ios"))]
        if id == PRIMARY_WINDOW_ID {
            // Make the launch window active so keyboard/click input works
            // immediately on platforms that separate hover tracking from focus.
            window.focus_window();
        }

        if let Some(gpu) = self.app.world.get_resource::<GpuDevice>() {
            #[cfg(not(target_arch = "wasm32"))]
            let size = native_surface_size(&window);
            #[cfg(target_arch = "wasm32")]
            let size = canvas_metrics
                .map(|metrics| metrics.size)
                .unwrap_or_else(|| window.inner_size());
            let extra_usage = self.surface_extra_usage(id);
            #[cfg(target_arch = "wasm32")]
            let reused_primary_surface = if id == PRIMARY_WINDOW_ID
                && let Some(mut surface) = self.pending_primary_surface.take()
            {
                surface.resize(&gpu, size.width.max(1), size.height.max(1));
                if let Err(error) = surface.set_present_mode(&gpu, descriptor.present_mode) {
                    eprintln!("failed to set the present mode of window {}: {error}", id.value());
                }
                self.surfaces.insert(id, surface);
                true
            } else {
                false
            };
            #[cfg(not(target_arch = "wasm32"))]
            let reused_primary_surface = false;
            if !reused_primary_surface {
                match Surface::new_with_usage(
                    &gpu,
                    window.clone(),
                    size.width.max(1),
                    size.height.max(1),
                    extra_usage,
                    SurfaceAlpha::from_transparency(descriptor.transparent),
                    self.surface_color_space(),
                    descriptor.present_mode,
                ) {
                    Ok(surface) => {
                        self.surfaces.insert(id, surface);
                    }
                    Err(e) => eprintln!("failed to create surface for window {}: {e}", id.value()),
                }
            };
        }

        #[cfg(not(target_arch = "wasm32"))]
        let size = native_surface_size(&window);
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
        let desktop_origin = window.inner_position().ok().map(|point| [point.x, point.y]);
        let maximized = window.is_maximized();
        let pixels_per_inch = monitor::window_pixels_per_inch(&window);
        #[cfg(not(target_arch = "wasm32"))]
        self.app
            .world
            .resource_mut::<acacia_window::NativeWindowHandles>()
            .insert(id, window.clone());
        let resolved_theme = resolved_window_theme(&window, descriptor.theme);
        // The mode the window was opened in, which is the one asked for
        // unless the platform has no exclusive fullscreen.
        let (mode, video_mode, monitor) = self.display_of(&window, fullscreen);
        self.windows.insert(id, window);
        #[cfg(target_os = "windows")]
        if self.input_enabled
            && id == PRIMARY_WINDOW_ID
            && let Some(window) = self.windows.get(&id)
            && let Some(hook) =
                super::platform_devices::windows_pen::WindowsPenHook::install(window, self.input_queue.clone())
        {
            self.windows_pen_hooks.insert(id, hook);
        }
        #[cfg(target_os = "ios")]
        if self.input_enabled
            && id == PRIMARY_WINDOW_ID
            && let Some(window) = self.windows.get(&id)
            && let Some(hook) = super::platform_devices::ios_pen::IosPenHook::install(window, self.input_queue.clone())
        {
            self.ios_pen_hooks.insert(id, hook);
        }
        self.update_window_state(id, |state| {
            state.width = size.width.max(1);
            state.height = size.height.max(1);
            state.scale_factor = scale_factor;
            state.desktop_origin = desktop_origin;
            state.maximized = maximized;
            state.pixels_per_inch = pixels_per_inch;
            state.title = descriptor.title.clone();
            state.fullscreen = mode;
            state.video_mode = video_mode;
            state.monitor.clone_from(&monitor);
            state.resizable = descriptor.resizable;
            state.transparent = descriptor.transparent;
            state.decorations = descriptor.decorations;
            state.click_through = descriptor.click_through;
            state.fit_primary_monitor = descriptor.fit_primary_monitor;
            state.always_on_top = descriptor.always_on_top;
            state.present_mode = descriptor.present_mode;
            state.cursor_visible = descriptor.cursor_visible
                && !(descriptor.cursor_lock_mode == CursorLockMode::Locked && applied_grab == CursorLockMode::Confined);
            state.cursor_grab = applied_grab;
            state.text_input_enabled = false;
            state.theme = resolved_theme;
        });
        let _ = self.apply_created_window_keep_screen_awake(id);
        self.apply_created_window_screen(id);
        true
    }

    /// Apply any standing keep-screen-awake request for a window whose native
    /// handle just came into existence, updating its reported state.
    pub(super) fn apply_created_window_keep_screen_awake(&mut self, id: AcaciaWindowId) -> bool {
        let applied = self.screen_awake.on_window_created(id);
        self.update_window_state(id, |state| state.keep_screen_awake = applied);
        applied
    }

    #[cfg(target_os = "macos")]
    pub(super) fn apply_macos_dark_appearance(&mut self) {
        if self.macos_dark_app_appearance {
            return;
        }
        let Some(mtm) = objc2::MainThreadMarker::new() else {
            return;
        };
        // SAFETY: `NSAppearanceNameDarkAqua` is an immutable AppKit string constant
        // initialized by the linked framework, read on the main thread.
        let name = unsafe { objc2_app_kit::NSAppearanceNameDarkAqua };
        let appearance = objc2_app_kit::NSAppearance::appearanceNamed(name);
        objc2_app_kit::NSApplication::sharedApplication(mtm).setAppearance(appearance.as_deref());
        self.macos_dark_app_appearance = true;
    }

    pub(super) fn remove_native_window(&mut self, id: AcaciaWindowId) {
        self.screen_awake.release_window(id);
        self.screen.forget(id);
        if let Some(mut handles) = self.app.world.get_resource_mut::<acacia_window::NativeWindowHandles>() {
            handles.remove(id);
        }
        if let Some(mut menus) = self.app.world.get_resource_mut::<acacia_window::WindowMenus>() {
            menus.remove(id);
        }
        self.surfaces.remove(&id);
        self.surface_work.remove(&id);
        self.candidate_areas.remove(&id);
        self.keyboard_modifiers.remove(&id);
        // A window that is gone takes its meaning with it, so the ids it used
        // are not held against whatever window is opened next.
        #[cfg(feature = "accessibility")]
        self.accessibility.remove(&id);
        if let Some(mut accessibility) = self.app.world.get_resource_mut::<WindowAccessibility>() {
            accessibility.forget(id);
        }
        #[cfg(target_os = "windows")]
        self.windows_pen_hooks.remove(&id);
        #[cfg(target_os = "ios")]
        self.ios_pen_hooks.remove(&id);
        if let Some(window) = self.windows.remove(&id) {
            self.native_window_ids.remove(&window.id());
        }
        self.remove_window_state(id);
    }

    pub(super) fn remove_window_state(&mut self, id: AcaciaWindowId) {
        if let Some(mut preparation) = self.app.world.get_resource_mut::<WindowPreparation>() {
            preparation.forget(id);
        }
        if let Some(mut requests) = self.app.world.get_resource_mut::<acacia_window::WindowCloseRequests>() {
            requests.forget(id);
        }
        if let Some(mut windows) = self.app.world.get_resource_mut::<Windows>() {
            windows.remove(id);
        }
        if let Some(mut frames) = self.app.world.get_resource_mut::<WindowInputFrames>() {
            frames.remove(id);
        }
        if let Some(mut dialogs) = self.app.world.get_resource_mut::<acacia_window::WindowFileDialogs>() {
            dialogs.remove_window(id);
        }
        if let Some(mut icons) = self.app.world.get_resource_mut::<acacia_window::WindowIcons>() {
            icons.remove_window(id);
        }
        sync_application_focus(&mut self.app.world);
    }

    pub(super) fn complete_window_present(&mut self, id: AcaciaWindowId) {
        let work = self.surface_work.entry(id).or_default();
        let first = !work.has_presented;
        work.presented();
        if !first {
            return;
        }
        let prepared = self
            .app
            .world
            .get_resource_mut::<WindowPreparation>()
            .is_some_and(|mut pending| pending.presented(id));
        #[cfg(all(not(any(target_os = "ios", target_os = "android")), not(target_arch = "wasm32")))]
        if (id != PRIMARY_WINDOW_ID || prepared)
            && let Some(window) = self.windows.get(&id)
        {
            window.set_visible(true);
        }
        #[cfg(any(target_os = "ios", target_os = "android", target_arch = "wasm32"))]
        let _ = prepared;
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn request_web_redraw(&self) {
        if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
            window.request_redraw();
        }
    }

    /// Extra surface texture-usage flags for the active render mode. Headless
    /// frame capture reads the primary window's presented texture back to the
    /// CPU, which requires `COPY_SRC`; every other surface stays present-only.
    fn surface_extra_usage(&self, id: AcaciaWindowId) -> TextureUsages {
        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
        {
            if id == PRIMARY_WINDOW_ID && self.capture.is_some() {
                return TextureUsages::COPY_SRC;
            }
        }
        let _ = id;
        TextureUsages::empty()
    }

    /// The color space window surfaces blend in, from the player settings. The
    /// web keeps linear: its primary surface is created with the GPU device,
    /// before project settings load.
    fn surface_color_space(&self) -> ColorSpace {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.player_config().color_space
        }
        #[cfg(target_arch = "wasm32")]
        {
            ColorSpace::Linear
        }
    }

    /// Rebuild the render surface for an existing window if it isn't already
    /// live. `create_native_window` builds the surface alongside the window on
    /// first launch; this is the mobile re-resume path, where the platform tore
    /// the surface down (dropped in `suspended`) but kept the window. A no-op
    /// when the surface already exists or the GPU/window aren't ready yet.
    pub(super) fn ensure_surface_for(&mut self, id: AcaciaWindowId) {
        if self.surfaces.contains_key(&id) {
            return;
        }
        let Some(window) = self.windows.get(&id).cloned() else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        let size = native_surface_size(&window);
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
            let (transparent, present_mode) = self
                .app
                .world
                .get_resource::<Windows>()
                .and_then(|windows| windows.get(id).map(|state| (state.transparent, state.present_mode)))
                .unwrap_or_default();
            match Surface::new_with_usage(
                &gpu,
                window.clone(),
                size.width.max(1),
                size.height.max(1),
                extra_usage,
                SurfaceAlpha::from_transparency(transparent),
                self.surface_color_space(),
                present_mode,
            ) {
                Ok(surface) => {
                    self.surfaces.insert(id, surface);
                }
                Err(e) => eprintln!("failed to create surface for window {}: {e}", id.value()),
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn frame_target_size(&self, id: AcaciaWindowId) -> PhysicalSize<u32> {
        self.windows
            .get(&id)
            .map(|window| native_surface_size(window))
            .unwrap_or_default()
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn frame_target_size(&self, id: AcaciaWindowId) -> PhysicalSize<u32> {
        self.canvas
            .as_ref()
            .filter(|_| id == PRIMARY_WINDOW_ID)
            .map(|canvas| PhysicalSize::new(canvas.width().max(1), canvas.height().max(1)))
            .unwrap_or_else(|| {
                self.windows
                    .get(&id)
                    .map(|window| window.inner_size())
                    .unwrap_or_default()
            })
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn sync_primary_canvas_backing_size(&mut self) {
        let Some(canvas) = self
            .canvas
            .clone()
            .or_else(|| self.windows.get(&PRIMARY_WINDOW_ID).and_then(|window| window.canvas()))
        else {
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
            current_width == width && current_height == height && (current_scale - scale_factor).abs() <= f64::EPSILON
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
        if let Some(gpu) = self.app.world.get_resource::<GpuDevice>()
            && let Some(surface) = self.surfaces.get_mut(&PRIMARY_WINDOW_ID)
        {
            surface.resize(&gpu, width, height);
        }
        self.push_window_event(PRIMARY_WINDOW_ID, WindowEventKind::Resized { width, height });
        self.push_window_event(PRIMARY_WINDOW_ID, WindowEventKind::Minimized(false));
    }
}

/// The size a native window opens at: its descriptor's, in physical pixels
/// like every other size of a window, whatever the scale of its monitor.
#[cfg(all(not(any(target_os = "ios", target_os = "android")), not(target_arch = "wasm32")))]
pub(super) fn opening_size(descriptor: &WindowDescriptor) -> winit::dpi::Size {
    PhysicalSize::new(descriptor.size.width, descriptor.size.height).into()
}

/// The resize a platform does not report for a size request it answered at
/// once: its answer, unless that is the size the window had `before` and its
/// state `held`, or it names no extent. Both count: a script's write puts the
/// size it asks for into the state before the window is asked.
pub(super) fn unreported_resize(
    before: PhysicalSize<u32>,
    held: Option<[u32; 2]>,
    answer: Option<PhysicalSize<u32>>,
) -> Option<PhysicalSize<u32>> {
    let unchanged = |size: &PhysicalSize<u32>| *size == before && held == Some([size.width, size.height]);
    answer.filter(|size| size.width > 0 && size.height > 0 && !unchanged(size))
}
