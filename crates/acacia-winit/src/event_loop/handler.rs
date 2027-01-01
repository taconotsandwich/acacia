#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use acacia_app::ApplicationLifecycle;
#[cfg(not(target_arch = "wasm32"))]
use acacia_app::FrameDemand;
use acacia_gpu::device::GpuDevice;
use acacia_input_core::PointerId;
use acacia_window::{
    PRIMARY_WINDOW_ID, PointerKind, WindowEventKind, WindowState, WindowTextEvent, WindowTheme, Windows,
};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, Ime, WindowEvent};
use winit::event_loop::ActiveEventLoop;
#[cfg(target_arch = "wasm32")]
use winit::platform::web::WindowExtWebSys;
use winit::window::WindowId as WinitWindowId;

use super::app_state::report_application_lifecycle;
use super::input::{
    ALTGR_REPORTS_CTRL_ALT, is_command_chord, key_control_name, pointer_left_window_event, wheel_window_event,
};
#[cfg(not(target_arch = "wasm32"))]
use super::input::{TouchKind, allocate_touch_slot, emit_touch_control_events, touch_window_events};
#[cfg(target_os = "ios")]
use super::ios_scene;
#[cfg(not(target_arch = "wasm32"))]
use super::native_surface_size;
#[cfg(any(not(target_os = "ios"), test))]
use super::requested_exit_code;
#[cfg(target_arch = "wasm32")]
use super::web::{WebFramePump, WebInputBridge, set_web_runtime_error, sync_canvas_backing_metrics};
use super::windows::from_winit_theme;
use super::{AcaciaApp, AcaciaEvent, monitor};

impl AcaciaApp {
    pub(super) fn resume_primary_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.windows.contains_key(&PRIMARY_WINDOW_ID) {
            // Re-resume after a suspend (mobile): the window survives but its
            // render surface was torn down by the platform and dropped in
            // `suspended`. Recreate the surface from the same window; the rest of
            // the one-time setup below has already run. Desktop never re-enters
            // here — `resumed` fires once at launch.
            self.ensure_surface_for(PRIMARY_WINDOW_ID);
            let work = self.surface_work.entry(PRIMARY_WINDOW_ID).or_default();
            work.suspended = false;
            work.reconfigured();
            self.update_window_state(PRIMARY_WINDOW_ID, |state| {
                #[cfg(not(target_os = "ios"))]
                {
                    state.focused = true;
                }
                state.resized = true;
            });
            self.request_frame();
            if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
                window.request_redraw();
            }
            return;
        }

        // The monitors are listed before the window opens, so what the app
        // asked of them while it was set up finds them.
        self.refresh_monitors(event_loop);
        let config = self.player_config();
        let (title, theme) = self
            .app
            .world
            .get_resource::<WindowState>()
            .map(|state| (state.title.clone(), state.theme))
            .unwrap_or_else(|| ("Acacia".to_string(), WindowTheme::System));
        let descriptor = acacia_window::engine::player_window_descriptor(&config, title, theme);

        self.ensure_window_state_from_descriptor(PRIMARY_WINDOW_ID, &descriptor);
        if !self.create_native_window(event_loop, PRIMARY_WINDOW_ID, &descriptor) {
            event_loop.exit();
        } else {
            // What the app asked of its windows while it was set up, before
            // there was a window, is carried out on the window it asked of.
            self.process_window_commands(event_loop, 0);
            self.request_frame();
        }

        // Install the browser input bridge and rAF frame pump against the
        // freshly-created primary window/canvas. The native window factory above
        // keeps `self.canvas` populated (clone, not take), so the listeners and
        // frame-target sizing can keep reading it.
        #[cfg(target_arch = "wasm32")]
        if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID).cloned() {
            if self.input_enabled
                && let Some(canvas) = self.canvas.clone()
            {
                self.web_input_bridge = Some(WebInputBridge::install(
                    &canvas,
                    self.input_queue.clone(),
                    window.clone(),
                    self.event_proxy().clone(),
                    self.web_motion_sensors.clone(),
                ));
            }
            self.web_frame_pump = Some(WebFramePump::start(
                window.clone(),
                self.event_proxy().clone(),
                self.web_frame_gate.clone(),
            ));
            window.request_redraw();
        }
    }

    pub(super) fn suspend_primary_window(&mut self) {
        // Mobile: the platform invalidates the render surface when the app is
        // backgrounded, and presenting to it afterward is undefined. Drop it so
        // the no-surface branch of `redraw` runs harmlessly until `resumed`
        // rebuilds it from the same window. Never delivered on desktop.
        self.surfaces.remove(&PRIMARY_WINDOW_ID);
        self.surface_work.entry(PRIMARY_WINDOW_ID).or_default().suspended = true;
        self.update_window_state(PRIMARY_WINDOW_ID, |state| state.focused = false);
    }
}

impl ApplicationHandler<AcaciaEvent> for AcaciaApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(not(target_os = "ios"))]
        if requested_exit_code(&self.app).is_some() {
            event_loop.exit();
            return;
        }
        self.pointer_conventions.refresh(event_loop);
        self.refresh_system_preferences(event_loop);
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if self.input_enabled {
            self.input_queue
                .lock()
                .expect("input queue lock poisoned")
                .set_motion_sensors_paused(false);
        }
        report_application_lifecycle(&mut self.app.world, |lifecycle| lifecycle.set_suspended(false));
        // winit reports aggregate UIApplication notifications on iOS. Only the
        // scene delegate owns that platform's window/surface lifecycle.
        #[cfg(target_os = "ios")]
        {
            self.ios_lifecycle.on_resumed();
            let _ = event_loop;
        }
        #[cfg(not(target_os = "ios"))]
        self.resume_primary_window(event_loop);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if self.input_enabled {
            self.input_queue
                .lock()
                .expect("input queue lock poisoned")
                .set_motion_sensors_paused(true);
        }
        #[cfg(not(target_os = "ios"))]
        {
            let _ = event_loop;
            self.suspend_primary_window();
        }
        report_application_lifecycle(&mut self.app.world, |lifecycle| lifecycle.set_suspended(true));
        #[cfg(target_os = "ios")]
        self.on_ios_suspended(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(not(target_os = "ios"))]
        let _ = event_loop;
        report_application_lifecycle(&mut self.app.world, ApplicationLifecycle::warn_low_memory);
        #[cfg(target_os = "ios")]
        self.on_ios_memory_warning(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WinitWindowId, event: WindowEvent) {
        let Some(id) = self.native_window_ids.get(&window_id).copied() else {
            return;
        };

        // winit can queue pre-attachment zero/safe-area extents. UIKit's live
        // window bounds, not that stale queued payload, own the Metal drawable.
        #[cfg(target_os = "ios")]
        let event = match event {
            WindowEvent::Resized(_) => WindowEvent::Resized(
                self.windows
                    .get(&id)
                    .map(|window| native_surface_size(window))
                    .unwrap_or_default(),
            ),
            event => event,
        };

        // The platform adapter reads every window event before the application
        // does: focus and geometry are facts it reports on too.
        #[cfg(feature = "accessibility")]
        if let (Some(adapter), Some(native)) = (self.accessibility.get_mut(&id), self.windows.get(&id)) {
            adapter.process_event(native, &event);
        }

        if matches!(event, WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. }) {
            let window = self.windows.get(&id);
            let origin = window
                .and_then(|window| window.inner_position().ok())
                .map(|point| [point.x, point.y]);
            let density = window.and_then(|window| monitor::window_pixels_per_inch(window));
            self.update_window_state(id, |state| {
                state.desktop_origin = origin;
                state.pixels_per_inch = density;
            });
        }
        // A move, a resize and a new scale are how a platform says a window
        // changed monitor or mode, so that is when its answer is read.
        if matches!(
            event,
            WindowEvent::Moved(_) | WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
        ) {
            self.read_window_display(id);
        }
        if matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } | WindowEvent::RedrawRequested
        ) {
            self.refresh_window_screen(id);
        }

        match event {
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                let work = self.surface_work.entry(id).or_default();
                work.minimized = false;
                work.reconfigured();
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
                            let scale = self.windows.get(&id).map(|window| window.scale_factor()).unwrap_or(1.0);
                            (size, scale)
                        })
                };

                // Maximizing and restoring both resize the window, so a
                // resize is when the platform's answer is read.
                let maximized = self.windows.get(&id).is_some_and(|window| window.is_maximized());
                self.update_window_state(id, |ws| {
                    ws.width = size.width;
                    ws.height = size.height;
                    #[cfg(target_arch = "wasm32")]
                    {
                        ws.scale_factor = scale_factor;
                    }
                    ws.minimized = false;
                    ws.maximized = maximized;
                    ws.resized = true;
                });
                if let Some(gpu) = self.app.world.get_resource::<GpuDevice>()
                    && let Some(surface) = self.surfaces.get_mut(&id)
                {
                    surface.resize(&gpu, size.width, size.height);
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
                self.surface_work.entry(id).or_default().minimized = true;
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
                    .map(|window| native_surface_size(window))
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
                        .or_else(|| self.windows.get(&id).map(|window| (window.inner_size(), scale_factor)))
                        .unwrap_or_else(|| (PhysicalSize::new(1, 1), scale_factor))
                };

                self.update_window_state(id, |ws| {
                    ws.width = size.width.max(1);
                    ws.height = size.height.max(1);
                    ws.scale_factor = scale_factor;
                    ws.minimized = false;
                    ws.resized = true;
                });
                if let Some(gpu) = self.app.world.get_resource::<GpuDevice>()
                    && let Some(surface) = self.surfaces.get_mut(&id)
                {
                    surface.resize(&gpu, size.width.max(1), size.height.max(1));
                    self.surface_work.entry(id).or_default().reconfigured();
                }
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
                if self
                    .app
                    .world
                    .get_resource_mut::<acacia_window::WindowCloseRequests>()
                    .is_some_and(|mut requests| requests.request(id))
                {
                    if let Some(window) = self.windows.get(&id) {
                        window.request_redraw();
                    }
                    return;
                }
                if id == PRIMARY_WINDOW_ID {
                    event_loop.exit();
                } else {
                    self.remove_native_window(id);
                }
            }

            WindowEvent::DroppedFile(path) => match path.into_os_string().into_string() {
                Ok(path) => self.push_window_event(id, WindowEventKind::FileDropped(path)),
                // Scripts take paths as text, which this one cannot be.
                Err(path) => tracing::warn!(?path, "dropped file path is not UTF-8; it is not reported"),
            },

            WindowEvent::Focused(focused) => {
                // A key-window notification does not activate an inactive
                // scene. Use its payload: winit delivers becomeKeyWindow
                // before UIKit has updated isKeyWindow.
                #[cfg(target_os = "ios")]
                let focused = {
                    if focused {
                        self.scene_key_window = Some(id);
                    }
                    ios_scene::snapshot().window_focused(focused)
                };
                if !focused {
                    self.keyboard_modifiers.remove(&id);
                }
                // The user can change a setting only in another app, which
                // had focus meanwhile.
                if focused {
                    self.pointer_conventions.refresh(event_loop);
                    self.refresh_system_preferences(event_loop);
                }
                #[cfg(all(target_os = "linux", feature = "x11"))]
                if focused && let Some(labels) = &self.key_labels {
                    labels.window_focused(&self.input_queue);
                }
                tracing::trace!(target: "acacia_winit::frame", ?id, focused, "window focus");
                self.report_window_focus(id, focused);
            }

            WindowEvent::Occluded(occluded) => {
                self.surface_work.entry(id).or_default().occluded = occluded;
                tracing::trace!(target: "acacia_winit::frame", ?id, occluded, "window occlusion");
            }

            WindowEvent::KeyboardInput { event, .. } => {
                let modifiers = self.keyboard_modifiers.get(&id).copied().unwrap_or_default();
                let name = key_control_name(event.physical_key, &event.logical_key);
                // Command chords may carry printable text, but it belongs to the command.
                if event.state == ElementState::Pressed
                    && !is_command_chord(modifiers, ALTGR_REPORTS_CTRL_ALT)
                    && let Some(text) = event.text.as_deref()
                {
                    self.push_text(id, text, WindowTextEvent::KeyText);
                }
                self.push_window_event(
                    id,
                    WindowEventKind::KeyboardInput {
                        control_path: format!("Keyboard/{name}"),
                        pressed: event.state == ElementState::Pressed,
                    },
                );
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            WindowEvent::ModifiersChanged(modifiers) => {
                self.keyboard_modifiers.insert(id, modifiers.state());
            }

            // Composition belongs to the window the platform reported it for.
            // An end is never suppressed: it can only clear state, so a window
            // whose capture was withdrawn mid-composition still hears it close.
            WindowEvent::Ime(ime) => match ime {
                Ime::Enabled if self.window_text_input_enabled(id) => {
                    self.push_window_event(id, WindowEventKind::Text(WindowTextEvent::CompositionStarted));
                }
                Ime::Preedit(text, selection) if self.window_text_input_enabled(id) => {
                    self.push_window_event(
                        id,
                        WindowEventKind::Text(WindowTextEvent::CompositionUpdated { text, selection }),
                    );
                }
                Ime::Commit(text) => self.push_text(id, &text, WindowTextEvent::Committed),
                Ime::Disabled => {
                    self.push_window_event(id, WindowEventKind::Text(WindowTextEvent::CompositionEnded));
                }
                Ime::Enabled | Ime::Preedit(_, _) => {}
            },

            WindowEvent::MouseInput { button, state, .. } => {
                self.push_window_event(
                    id,
                    WindowEventKind::PointerButton {
                        pointer: PointerId::MOUSE,
                        kind: PointerKind::Mouse,
                        button: crate::window_input::mouse_button(button),
                        pressed: state == ElementState::Pressed,
                    },
                );
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            WindowEvent::CursorMoved { position, .. } => {
                self.push_window_event(
                    id,
                    WindowEventKind::PointerMoved {
                        pointer: PointerId::MOUSE,
                        kind: PointerKind::Mouse,
                        x: position.x as f32,
                        y: position.y as f32,
                        pressure: None,
                    },
                );
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            WindowEvent::MouseWheel { delta, phase, .. } => {
                self.push_window_event(id, wheel_window_event(delta, phase));
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            WindowEvent::CursorLeft { .. } => {
                self.push_window_event(id, pointer_left_window_event());
                #[cfg(target_arch = "wasm32")]
                self.request_web_redraw();
            }

            // Native touch (iOS/Android). The web build routes touch, to
            // gameplay and the window alike, through the canvas pointer
            // listeners in `WebInputBridge` instead, so this arm is compiled
            // out there to avoid double-reporting the same contact.
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::Touch(touch) => {
                let kind = match touch.phase {
                    winit::event::TouchPhase::Started => TouchKind::Began,
                    winit::event::TouchPhase::Moved => TouchKind::Moved,
                    winit::event::TouchPhase::Ended => TouchKind::Ended,
                    winit::event::TouchPhase::Cancelled => TouchKind::Canceled,
                };
                let Some(slot) = allocate_touch_slot(&mut self.touch_slots, touch.id, kind == TouchKind::Began) else {
                    return;
                };
                let position = [touch.location.x as f32, touch.location.y as f32];
                let pressure = touch.force.map(|force| force.normalized() as f32);
                let previous_position = self.touch_positions[slot];
                emit_touch_control_events(
                    slot,
                    kind,
                    position,
                    previous_position,
                    pressure,
                    |control_path, value| {
                        self.push_input(control_path, value);
                    },
                );
                self.touch_positions[slot] = position;
                // The same contact is a pointer on this window: UI routing
                // reads the window's own pointer set, where a finger keeps its
                // identity instead of arriving as the mouse.
                for event in touch_window_events(slot, kind, position, pressure) {
                    self.push_window_event(id, event);
                }
                if kind.is_terminal() {
                    self.touch_slots[slot] = None;
                }
            }

            WindowEvent::ThemeChanged(theme) => {
                self.update_window_state(id, |state| state.theme = from_winit_theme(theme));
                self.request_event_update();
            }

            WindowEvent::RedrawRequested => {
                #[cfg(not(target_arch = "wasm32"))]
                self.surface_work.entry(id).or_default().request();
                self.redraw(event_loop);
            }

            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: winit::event::DeviceEvent,
    ) {
        // Raw motion reaches the window that holds its cursor whether or not
        // gameplay reads input here: an editor reads it there for its game.
        let motion = self
            .app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| crate::window_input::motion_window_event(&event, &windows));
        if let Some(motion) = motion {
            self.push_window_event(motion.id, motion.kind);
        }
        if !self.input_enabled {
            return;
        }
        let focused = self
            .app
            .world
            .get_resource::<WindowState>()
            .is_some_and(|state| state.focused);
        if let Some(event) = crate::window_input::adapt_device_motion(&event, focused) {
            self.input_queue
                .lock()
                .expect("input queue lock poisoned")
                .push_control(event);
            self.request_event_update();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: AcaciaEvent) {
        match event {
            // Natively a wake only has to end the loop's wait: `about_to_wait`
            // draws once the window's pending events are in. Drawing here would
            // let a wake that lands during every frame keep the loop draining
            // its user events, and input, resizes and redraws would starve.
            #[cfg(not(target_arch = "wasm32"))]
            AcaciaEvent::Redraw => {}
            #[cfg(target_arch = "wasm32")]
            AcaciaEvent::Redraw => self.redraw(_event_loop),
            #[cfg(target_os = "ios")]
            AcaciaEvent::IosSceneChanged => self.sync_ios_scene(_event_loop),
            #[cfg(target_os = "macos")]
            AcaciaEvent::Menu(event) => self.activate_native_menu(event),
            #[cfg(target_os = "macos")]
            AcaciaEvent::ContextMenuClosed(window, request) => self.close_native_context(window, request),
            #[cfg(target_os = "macos")]
            AcaciaEvent::OpenFiles(paths) => {
                if let Some(mut pending) = self
                    .app
                    .world
                    .get_resource_mut::<acacia_window::engine::PendingOpenFiles>()
                {
                    pending.extend(paths);
                } else {
                    let mut pending = acacia_window::engine::PendingOpenFiles::default();
                    pending.extend(paths);
                    self.app.world.insert_resource(pending);
                }
                self.request_event_update();
            }
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            AcaciaEvent::Clipboard(id, result) => {
                if self.windows.contains_key(&id) {
                    self.push_window_event(id, WindowEventKind::Clipboard(result));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            AcaciaEvent::SurfaceReady(id) => {
                if let Some(work) = self.surface_work.get_mut(&id) {
                    work.waiting = false;
                    if work.runnable()
                        && let Some(window) = self.windows.get(&id)
                    {
                        window.request_redraw();
                    }
                }
            }
            #[cfg(target_os = "linux")]
            AcaciaEvent::DoubleClickInterval(interval) => {
                self.pointer_conventions.set_portal_interval(interval);
                self.pointer_conventions.refresh(_event_loop);
            }
            #[cfg(target_arch = "wasm32")]
            AcaciaEvent::WebPointer(event) => {
                self.push_window_event(PRIMARY_WINDOW_ID, event);
                self.request_web_redraw();
            }
            #[cfg(target_arch = "wasm32")]
            AcaciaEvent::WebMotionSensorsChanged => {
                if let Some(sensors) = &self.web_motion_sensors {
                    sensors.sync_pending_enabled();
                }
            }
            #[cfg(target_arch = "wasm32")]
            AcaciaEvent::WebMotionCleanup => {
                if let Some(sensors) = &self.web_motion_sensors {
                    sensors.clear_retired_closures();
                }
            }
            #[cfg(feature = "accessibility")]
            AcaciaEvent::Accessibility(event) => self.on_accessibility_event(event),
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        self.poll_monitors(_event_loop);
        #[cfg(all(target_os = "linux", feature = "wayland"))]
        if let Some(labels) = &mut self.key_labels {
            labels.about_to_wait(&self.input_queue);
        }
        #[cfg(target_os = "ios")]
        if !self.ios_scene_ready() {
            self.flush_pending_ios_lifecycle(_event_loop);
            _event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            return;
        }
        if !self.has_frame_work() {
            #[cfg(not(target_arch = "wasm32"))]
            _event_loop.set_control_flow(self.native_idle_control_flow());
            #[cfg(target_arch = "wasm32")]
            _event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            // A hidden or pending primary surface must not stop simulation.
            // Native redraw delivery is not guaranteed for minimized windows.
            if self.native_frame_due() {
                self.redraw(_event_loop);
            }

            for (id, work) in &self.surface_work {
                if work.runnable()
                    && let Some(window) = self.windows.get(id)
                {
                    window.request_redraw();
                }
            }
            let demand = self.app.world.resource::<FrameDemand>();
            let timed_work = demand.has_update_work()
                || (demand.has_render_work()
                    && self.surface_work.values().any(|work| work.available() && !work.waiting));
            let flow = if timed_work {
                if let Some(target) = self.native_frame_interval() {
                    winit::event_loop::ControlFlow::WaitUntil(
                        self.last_frame_start.unwrap_or_else(Instant::now) + target,
                    )
                } else {
                    winit::event_loop::ControlFlow::Poll
                }
            } else {
                self.native_idle_control_flow()
            };
            _event_loop.set_control_flow(flow);
        }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
                window.request_redraw();
            }
            if self.has_render_work() {
                for (id, window) in &self.windows {
                    if *id != PRIMARY_WINDOW_ID {
                        window.request_redraw();
                    }
                }
            }
            // A visible page sleeps until its next animation frame or input
            // event. A hidden page gets no animation frames, so the loop runs
            // its update-only frames itself and sleeps until the next is due.
            if self.web_hidden_frame_delay().is_some() {
                self.web_frame_gate.set(true);
                self.redraw(_event_loop);
            }
            let flow = self.web_hidden_frame_delay().map_or(
                winit::event_loop::ControlFlow::Wait,
                winit::event_loop::ControlFlow::wait_duration,
            );
            _event_loop.set_control_flow(flow);
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.finish_exiting();
    }
}

impl AcaciaApp {
    /// Release platform wake assertions and native resources, then shut down
    /// the application. Invoked from `ApplicationHandler::exiting`.
    pub(super) fn finish_exiting(&mut self) {
        self.screen_awake.release_all();
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.clipboard.take();
        #[cfg(all(target_os = "linux", feature = "wayland"))]
        if let Some(labels) = self.key_labels.take() {
            labels.close();
        }
        self.app.shutdown();

        #[cfg(target_arch = "wasm32")]
        if let Some(failure) = self.app.observe_shutdown_failure() {
            set_web_runtime_error(format!("Acacia application shutdown failed: {failure}"));
        }
    }
}
