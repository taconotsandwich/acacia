#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use acacia_app::{FrameExecution, Time};
use acacia_core::WindowId as AcaciaWindowId;
use acacia_ecs::FixedTimestep;
use acacia_gpu::TextureStore;
use acacia_gpu::device::GpuDevice;
use acacia_gpu::surface::{Surface, SurfaceFrame};
use acacia_render::FrameTarget;
#[cfg(target_os = "macos")]
use acacia_window::WindowTheme;
use acacia_window::{
    CurrentRenderWindow, CursorIcon as AcaciaCursorIcon, PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowState,
    Windows,
};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::CursorIcon;

use super::display::asked_displays;
#[cfg(not(target_os = "macos"))]
use super::menu;
#[cfg(not(target_os = "ios"))]
use super::requested_exit_code;
#[cfg(target_arch = "wasm32")]
use super::surface_work::web_now;
use super::surface_work::{SurfaceRecovery, SurfaceWork};
#[cfg(target_arch = "wasm32")]
use super::web::set_web_runtime_error;
use super::windows::{resolved_window_theme, winit_theme};
use super::{AcaciaApp, acquisition, drain_window_commands_into_scratch};

impl AcaciaApp {
    pub(super) fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        // UIKit may deactivate the scene before its queued engine event is
        // delivered. Never consume demand or present during that interval.
        #[cfg(target_os = "ios")]
        if !self.ios_scene_ready() {
            return;
        }
        // On web the frame pump arms `web_frame_gate` once per animation frame and
        // emits both a `request_redraw()` and a user event; either may reach
        // `redraw()`, and `about_to_wait`/input handlers queue further redraws.
        // Consume the gate so the frame's work runs at most once per rAF tick.
        // A hidden page gets no animation frames: `about_to_wait` arms the gate
        // for its update-only frames, which run only once they are due.
        #[cfg(target_arch = "wasm32")]
        {
            if !self.web_frame_gate.replace(false) {
                return;
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        let due = self.native_frame_due();
        #[cfg(target_arch = "wasm32")]
        let due = self.web_hidden_frame_delay().is_none_or(|delay| delay.is_zero());
        let execution = if due {
            self.take_frame_execution()
        } else if self.surface_work.values().any(SurfaceWork::runnable) {
            Some(FrameExecution::RenderOnly)
        } else {
            None
        };
        let Some(execution) = execution else {
            return;
        };
        #[cfg(not(target_arch = "wasm32"))]
        let frame_started = tracing::enabled!(target: "acacia_winit::frame", tracing::Level::TRACE).then(Instant::now);
        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
        let timing_started = self
            .frame_timing_report
            .as_ref()
            .is_some_and(|report| !report.is_done())
            .then(Instant::now);

        #[cfg(not(target_arch = "wasm32"))]
        {
            if due {
                self.last_frame_start = Some(Instant::now());
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            if due {
                self.web_last_frame_start = web_now();
            }
        }

        let frame_delta = if execution.updates() {
            self.app.world.get_resource_mut::<Time>().map(|mut time| {
                acacia_app::engine::TimeState::of_mut(&mut time).update_before_schedule();
                time.delta_time()
            })
        } else {
            None
        };
        if let (Some(dt), Some(mut fs)) = (frame_delta, self.app.world.get_resource_mut::<FixedTimestep>()) {
            fs.delta_secs = dt;
        }

        if execution.updates() {
            #[cfg(target_os = "ios")]
            self.ios_lifecycle.on_update_ran();
            let waits: Vec<_> = self
                .surface_work
                .iter()
                .map(|(id, work)| (*id, work.wait_seconds()))
                .collect();
            for (id, seconds) in waits {
                self.update_window_state(id, |state| state.presentation_wait_seconds = seconds);
            }
            self.advance_window_input_frames();
            #[cfg(not(target_os = "macos"))]
            menu::route_menu_shortcuts_in_world(&mut self.app.world);
        }

        // Every window command an update queues is carried out once its frame
        // is presented, so one already waiting was queued between frames.
        let queued_between_frames = self
            .app
            .world
            .get_resource::<WindowCommands>()
            .map_or(0, |commands| commands.queue.len());
        let mut steps = RedrawSteps {
            host: self,
            event_loop,
            execution,
            queued_between_frames,
            #[cfg(not(target_arch = "wasm32"))]
            started: frame_started,
            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
            timing_started,
        };
        let ran = crate::window_input::run_frame_steps(&mut steps, execution.updates());
        #[cfg(target_arch = "wasm32")]
        if let Some(sensors) = &self.web_motion_sensors {
            sensors.sync_pending_enabled();
        }
        if ran {
            #[cfg(not(target_os = "ios"))]
            if requested_exit_code(&self.app).is_some() {
                event_loop.exit();
            } else {
                #[cfg(target_arch = "wasm32")]
                if self.has_frame_work()
                    && let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID)
                {
                    window.request_redraw();
                }
            }
        }
    }

    /// Carry out the queued window commands, the first `queued_between_frames`
    /// of which were queued between frames rather than by the frame that just
    /// ran: those waited for the end of a frame they had nothing to do with,
    /// so whatever queued them should queue them from an update instead.
    pub(super) fn process_window_commands(&mut self, event_loop: &ActiveEventLoop, queued_between_frames: usize) {
        let mut drained = std::mem::take(&mut self.window_command_scratch);
        {
            let Some(mut cmds) = self.app.world.get_resource_mut::<WindowCommands>() else {
                drained.clear();
                self.window_command_scratch = drained;
                return;
            };
            drain_window_commands_into_scratch(&mut cmds, &mut drained);
        }
        debug_assert!(
            queued_between_frames == 0,
            "window commands queued between frames waited for the end of the next one: {:?}",
            &drained[..queued_between_frames.min(drained.len())],
        );

        let displays = asked_displays(&drained);
        if !displays.is_empty() {
            // winit panics when it is handed a monitor that is gone, so a
            // request is carried out on the monitors there are now.
            self.refresh_monitors(event_loop);
        }
        for cmd in drained.drain(..) {
            match cmd {
                WindowCommand::Create { id, descriptor } => {
                    self.ensure_window_state_from_descriptor(id, &descriptor);
                    if self.create_native_window(event_loop, id, &descriptor) {
                        // A window just made has not been drawn yet.
                        self.request_frame();
                    } else {
                        self.remove_window_state(id);
                    }
                }
                WindowCommand::SetTitle { id, title } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_title(&title);
                    }
                    self.update_window_state(id, |state| state.title = title.clone());
                }
                WindowCommand::SetMinSize { id, size } => {
                    let size = size.map(|[width, height]| [width.max(1), height.max(1)]);
                    if let Some(window) = self.windows.get(&id) {
                        window.set_min_inner_size(size.map(|[width, height]| PhysicalSize::new(width, height)));
                    }
                    self.update_window_state(id, |state| state.min_size = size);
                }
                WindowCommand::SetMaxSize { id, size } => {
                    let size = size.map(|[width, height]| [width.max(1), height.max(1)]);
                    if let Some(window) = self.windows.get(&id) {
                        window.set_max_inner_size(size.map(|[width, height]| PhysicalSize::new(width, height)));
                    }
                    self.update_window_state(id, |state| state.max_size = size);
                }
                WindowCommand::SetPosition { id, position } => {
                    // winit places a window by its frame, and the position
                    // names its client area, so the frame moves by how far
                    // the client area sits inside it. A platform that keeps
                    // windows from placing themselves has no position.
                    let placed = self.windows.get(&id).and_then(|window| {
                        let inner = window.inner_position().ok()?;
                        let outer = window.outer_position().ok()?;
                        window.set_outer_position(PhysicalPosition::new(
                            position[0] - (inner.x - outer.x),
                            position[1] - (inner.y - outer.y),
                        ));
                        Some(position)
                    });
                    self.update_window_state(id, |state| state.desktop_origin = placed);
                }
                WindowCommand::SetMaximized { id, maximized } => {
                    // What the platform says once asked: a platform that
                    // maximizes later reports it with the resize it makes,
                    // and one that cannot maximize says the window is not.
                    let maximized = self.windows.get(&id).map_or(maximized, |window| {
                        window.set_maximized(maximized);
                        window.is_maximized()
                    });
                    self.update_window_state(id, |state| state.maximized = maximized);
                }
                WindowCommand::SetDocumentEdited { id, edited } => {
                    #[cfg(target_os = "macos")]
                    if let Some(window) = self.windows.get(&id) {
                        use winit::platform::macos::WindowExtMacOS;
                        window.set_document_edited(edited);
                    }
                    #[cfg(not(target_os = "macos"))]
                    let _ = (id, edited);
                }
                WindowCommand::SetSize { id, width, height } => {
                    let width = width.max(1);
                    let height = height.max(1);
                    if let Some(window) = self.windows.get(&id) {
                        // The state takes the size the platform gives the
                        // window, which may not be the one asked for, when
                        // the resize is reported. A platform that answers at
                        // once reports none, so its answer is handled as one.
                        let native = window.id();
                        let before = window.inner_size();
                        let answer = window.request_inner_size(PhysicalSize::new(width, height));
                        let windows = self.app.world.get_resource::<Windows>();
                        let held = windows.and_then(|windows| windows.get(id).map(|state| [state.width, state.height]));
                        if let Some(size) = super::windows::unreported_resize(before, held, answer) {
                            self.window_event(event_loop, native, WindowEvent::Resized(size));
                        }
                    } else {
                        self.update_window_state(id, |state| {
                            state.width = width;
                            state.height = height;
                            state.resized = true;
                        });
                    }
                }
                WindowCommand::SetFullscreen { id, mode } => self.apply_fullscreen(id, mode, &displays[&id]),
                WindowCommand::SetMonitor { id, name } => self.apply_monitor(id, &name, &displays[&id]),
                WindowCommand::SetVideoMode { id, mode } => self.apply_video_mode(id, mode, &displays[&id]),
                WindowCommand::SetResizable { id, resizable } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_resizable(resizable);
                    }
                    self.update_window_state(id, |state| state.resizable = resizable);
                }
                WindowCommand::SetPresentMode { id, mode } => {
                    if let Some(gpu) = self.app.world.get_resource::<GpuDevice>()
                        && let Some(surface) = self.surfaces.get_mut(&id)
                        && let Err(err) = surface.set_present_mode(&gpu, mode)
                    {
                        eprintln!("failed to update present mode for window {}: {err}", id.value());
                    }
                    self.update_window_state(id, |state| state.present_mode = mode);
                    self.surface_work.entry(id).or_default().reconfigured();
                    self.request_frame();
                }
                WindowCommand::SetCursorVisible { id, .. }
                | WindowCommand::SetCursorGrab { id, .. }
                | WindowCommand::SetCursorIcon { id, .. }
                | WindowCommand::SetCursorImage { id, .. } => self.apply_pointer_command(event_loop, id, &cmd),
                WindowCommand::SetTextInputPurpose { id, purpose } => {
                    self.update_window_state(id, |state| state.text_input_purpose = purpose);
                    self.apply_text_capture(id);
                }
                WindowCommand::SetTextInputEnabled { id, enabled } => {
                    self.update_window_state(id, |state| state.text_input_enabled = enabled);
                    self.apply_text_capture(id);
                }
                WindowCommand::SetImeCandidateArea { id, area } => {
                    match area {
                        Some(area) => self.candidate_areas.insert(id, area),
                        None => self.candidate_areas.remove(&id),
                    };
                    self.update_window_state(id, |state| state.ime_candidate_area = area);
                    self.apply_text_capture(id);
                }
                WindowCommand::ReadClipboardText { id, request } => {
                    self.exchange_clipboard(id, request, None);
                }
                WindowCommand::WriteClipboardText { id, request, text } => {
                    self.exchange_clipboard(id, request, Some(text));
                }
                WindowCommand::RequestClose { id } => {
                    self.update_window_state(id, |state| state.close_requested = true);
                    if id == PRIMARY_WINDOW_ID {
                        event_loop.exit();
                    } else {
                        self.remove_native_window(id);
                    }
                }
                WindowCommand::RequestAttention { id } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.request_user_attention(Some(winit::window::UserAttentionType::Informational));
                    }
                }
                WindowCommand::Focus { id } => {
                    if let Some(window) = self.windows.get(&id) {
                        if window.is_minimized().unwrap_or(false) {
                            window.set_minimized(false);
                        }
                        window.set_visible(true);
                        window.focus_window();
                    }
                }
                WindowCommand::SetTheme { id, theme } => {
                    #[cfg(target_os = "macos")]
                    if theme == WindowTheme::Dark {
                        self.apply_macos_dark_appearance();
                    }
                    let resolved = if let Some(window) = self.windows.get(&id) {
                        window.set_theme(winit_theme(theme));
                        resolved_window_theme(window, theme)
                    } else {
                        theme
                    };
                    self.update_window_state(id, |state| state.theme = resolved);
                }
                WindowCommand::SetKeepScreenAwake { id, keep_awake } => {
                    self.apply_keep_screen_awake_command(id, keep_awake);
                }
                WindowCommand::SetAllowedOrientations { id, allowed } => {
                    self.apply_allowed_orientations_command(id, allowed);
                }
                WindowCommand::SetIcon { id, icon } => {
                    if let Some(window) = self.windows.get(&id).cloned()
                        && self.apply_window_icon_support(id, window_icon_unsupported(&window))
                    {
                        match icon {
                            Some(image) => {
                                match winit::window::Icon::from_rgba(image.rgba.to_vec(), image.width, image.height) {
                                    Ok(native_icon) => window.set_window_icon(Some(native_icon)),
                                    Err(error) => {
                                        let window = id.value();
                                        tracing::warn!(window, %error, "failed to create native window icon");
                                    }
                                }
                            }
                            None => window.set_window_icon(None),
                        }
                    }
                }
            }
        }
        self.window_command_scratch = drained;
    }

    pub(super) fn apply_keep_screen_awake_command(&mut self, id: AcaciaWindowId, keep_awake: bool) {
        let has_native_window = self.windows.contains_key(&id);
        let applied = self.screen_awake.request(id, keep_awake, has_native_window);
        self.update_window_state(id, |state| state.keep_screen_awake = applied);
    }

    /// Return `true` if runtime window icons are supported on this backend:
    /// `unsupported` is the reason they are not. Logs one warning the first
    /// time an unsupported platform/backend is asked.
    pub(super) fn apply_window_icon_support(&mut self, id: AcaciaWindowId, unsupported: Option<&'static str>) -> bool {
        match unsupported {
            None => true,
            Some(reason) => {
                if !self.warned_window_icon_unsupported {
                    self.warned_window_icon_unsupported = true;
                    tracing::warn!(
                        window = id.value(),
                        %reason,
                        "runtime window icon is not supported on this platform"
                    );
                }
                false
            }
        }
    }

    /// Takes a frame from every window surface that has render work, the
    /// primary first, and imports each one as that window's render target.
    fn acquire_window_frames(&mut self) -> Vec<WindowFrame> {
        acquisition::acquire(self)
    }

    /// Brings back a window surface that gave no frame, as wgpu documents for
    /// each acquire error, and keeps the window's demand for one more frame
    /// so it presents without waiting for input.
    pub(super) fn recover_surface(&mut self, id: AcaciaWindowId, err: &acacia_gpu::GpuError) {
        let recovery = SurfaceRecovery::for_issue(err.surface_issue());
        match recovery {
            SurfaceRecovery::Reconfigure => {
                let size = self.frame_target_size(id);
                if let (Some(gpu), Some(surface)) =
                    (self.app.world.get_resource::<GpuDevice>(), self.surfaces.get_mut(&id))
                {
                    surface.resize(&gpu, size.width, size.height);
                }
            }
            SurfaceRecovery::Recreate => {
                self.surfaces.remove(&id);
                self.ensure_surface_for(id);
            }
            SurfaceRecovery::Retry => {}
        }
        let has_surface = self.surfaces.contains_key(&id);
        let work = self.surface_work.entry(id).or_default();
        if has_surface {
            work.acquire_failed();
        } else {
            work.surface_gone();
        }
        tracing::trace!(target: "acacia_winit::frame", window = id.value(), ?recovery,
            retry = work.runnable(), "surface recovered after a failed acquire");
    }

    /// Draws each acquired window frame. The first runs the frame's render
    /// schedule, which prepares the content of every window once; each other
    /// window then draws its own render graph from that content. False when a
    /// render system panicked on the web.
    fn render_window_frames(&mut self, frames: &[WindowFrame]) -> bool {
        let Some((first, rest)) = frames.split_first() else {
            return true;
        };
        self.app.world.insert_resource(first.target.clone());
        self.app.world.insert_resource(CurrentRenderWindow(first.id));
        #[cfg(not(target_arch = "wasm32"))]
        let rendered = {
            self.app.run_frame(FrameExecution::RenderOnly);
            true
        };
        #[cfg(target_arch = "wasm32")]
        let rendered = match self.app.run_frame_guarded(FrameExecution::RenderOnly) {
            Ok(()) => true,
            Err(err) => {
                set_web_runtime_error(format!("Acacia runtime update failed: {}", err.message));
                false
            }
        };
        if rendered {
            for frame in rest {
                self.app.world.insert_resource(frame.target.clone());
                self.app.world.insert_resource(CurrentRenderWindow(frame.id));
                // Another window draws no camera: only the default output,
                // with that window's own content.
                acacia_render::drive_render_pipeline(
                    &mut self.app.world,
                    |_| Ok(()),
                    |world, frame, ()| {
                        frame.render_output(world, acacia_render::RenderOutputDescriptor::default());
                    },
                );
            }
        }
        self.app.world.insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));
        rendered
    }

    fn present_window_frame(&mut self, window_frame: WindowFrame, event_loop: &ActiveEventLoop) {
        let WindowFrame { id, frame, .. } = window_frame;
        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
        let exit_after_capture = id == PRIMARY_WINDOW_ID && self.capture_frame(&frame);
        #[cfg(not(all(not(target_arch = "wasm32"), feature = "frame-capture")))]
        let _ = event_loop;

        if let Err(err) = Surface::present(frame) {
            eprintln!("failed to present surface frame for window {}: {err}", id.value());
        } else {
            self.complete_window_present(id);
        }

        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
        if exit_after_capture {
            event_loop.exit();
        }
    }

    /// Headless frame capture (native only): copies the freshly rendered
    /// swapchain texture back to the CPU before it is presented. True once the
    /// requested frame has been written, so the app can exit.
    #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
    fn capture_frame(&mut self, frame: &SurfaceFrame) -> bool {
        let Some(capture) = self.capture.as_mut() else {
            return false;
        };
        if capture.needs_readback() {
            frame.schedule_present_with_submission();
        }
        let Some(gpu) = self.app.world.get_resource::<GpuDevice>() else {
            return false;
        };
        capture.on_frame(&gpu, &frame.texture)
    }
    #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
    fn record_frame_timing(&mut self, started: Instant, finished: Instant) {
        let Some(report) = &mut self.frame_timing_report else {
            return;
        };
        if let Some(summary) = report.record_frame(started, finished) {
            tracing::info!(target: "acacia_winit::frame_timing", "{summary}");
        }
        if !report.is_done() {
            self.request_frame();
        }
    }
}

/// One redraw of the app's windows, step by step, in the order
/// [`crate::window_input::run_frame_steps`] runs the steps.
struct RedrawSteps<'a> {
    host: &'a mut AcaciaApp,
    event_loop: &'a ActiveEventLoop,
    execution: FrameExecution,
    /// How many window commands were waiting when the frame started.
    queued_between_frames: usize,
    #[cfg(not(target_arch = "wasm32"))]
    started: Option<Instant>,
    #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
    timing_started: Option<Instant>,
}

impl crate::window_input::FrameSteps for RedrawSteps<'_> {
    /// The frames the windows were drawn into, and whether drawing failed.
    type Drawn = (Vec<WindowFrame>, bool);

    // Simulation/input are independent of native drawable availability.
    // Only render schedules require an imported swapchain target.
    fn update(&mut self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        self.host.app.run_frame(FrameExecution::UpdateOnly);
        #[cfg(target_arch = "wasm32")]
        if let Err(err) = self.host.app.run_frame_guarded(FrameExecution::UpdateOnly) {
            set_web_runtime_error(format!("Acacia runtime update failed: {}", err.message));
            self.event_loop.exit();
            return false;
        }
        // The update has read what resized since the last one. What resizes
        // from here on, the window commands it queued included, is the next
        // update's to read.
        if let Some(mut state) = self.host.app.world.get_resource_mut::<WindowState>() {
            state.resized = false;
        }
        if let Some(mut windows) = self.host.app.world.get_resource_mut::<Windows>() {
            for state in windows.states.values_mut() {
                state.resized = false;
            }
        }
        true
    }

    fn draw(&mut self) -> Self::Drawn {
        let host = &mut *self.host;
        let updates = self.execution.updates();
        #[cfg(target_arch = "wasm32")]
        host.sync_primary_canvas_backing_size();

        host.refresh_content_readiness();
        host.request_changed_windows();
        let frames = if self.execution.renders() || host.surface_work.values().any(SurfaceWork::runnable) {
            host.acquire_window_frames()
        } else {
            Vec::new()
        };

        // A frame that updated but does not render still ends: the systems a
        // rendered frame runs at PostRender run once after its update half.
        #[cfg(not(target_arch = "wasm32"))]
        let failed = {
            if !frames.is_empty() {
                host.render_window_frames(&frames);
            } else if updates {
                host.app.end_unrendered_frame();
            }
            if let Some(started) = self.started {
                tracing::trace!(target: "acacia_winit::frame", elapsed_us = started.elapsed().as_micros() as u64,
                    updates, renders = frames.len(), "frame schedule complete");
            }
            false
        };
        #[cfg(target_arch = "wasm32")]
        let failed = if !frames.is_empty() {
            !host.render_window_frames(&frames)
        } else if updates {
            if let Err(err) = host.app.end_unrendered_frame_guarded() {
                set_web_runtime_error(format!("Acacia runtime update failed: {}", err.message));
                true
            } else {
                false
            }
        } else {
            false
        };

        // The frame that just ran settled what every window means; the
        // platform hears about it before this frame is presented.
        #[cfg(feature = "accessibility")]
        host.publish_accessibility();

        if !frames.is_empty() {
            if let Some(mut textures) = host.app.world.get_resource_mut::<TextureStore>() {
                for frame in &frames {
                    let _ = textures.remove_imported(frame.target.texture);
                }
            }
            host.app.world.remove_resource::<FrameTarget>();
        }
        (frames, failed)
    }

    fn present(&mut self, (frames, failed): Self::Drawn) -> bool {
        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
        let rendered = !frames.is_empty();
        for frame in frames {
            self.host.present_window_frame(frame, self.event_loop);
        }
        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
        if rendered && let Some(started) = self.timing_started {
            self.host.record_frame_timing(started, Instant::now());
        }
        if failed {
            self.event_loop.exit();
        }
        !failed
    }

    fn apply_window_work(&mut self) {
        self.host
            .process_window_commands(self.event_loop, self.queued_between_frames);
        self.host.sync_native_menu();
        #[cfg(target_os = "macos")]
        self.host.sync_native_contexts();
        self.host.apply_cursor_state(self.event_loop);
    }
}

/// A window's surface frame, imported as its render target until presented.
pub(super) struct WindowFrame {
    pub(super) id: AcaciaWindowId,
    pub(super) frame: SurfaceFrame,
    pub(super) target: FrameTarget,
}

/// The platform shape winit draws for one of the engine's cursor icons, or
/// the default one for a shape with no arm here. `Hidden` never reaches here:
/// hiding the pointer is a visibility call, not a shape, so the caller
/// handles it before asking for one.
pub(super) fn winit_cursor_icon(icon: AcaciaCursorIcon) -> CursorIcon {
    match icon {
        AcaciaCursorIcon::Pointer => CursorIcon::Pointer,
        AcaciaCursorIcon::Text => CursorIcon::Text,
        AcaciaCursorIcon::Crosshair => CursorIcon::Crosshair,
        AcaciaCursorIcon::Move => CursorIcon::Move,
        AcaciaCursorIcon::Grab => CursorIcon::Grab,
        AcaciaCursorIcon::Grabbing => CursorIcon::Grabbing,
        AcaciaCursorIcon::NotAllowed => CursorIcon::NotAllowed,
        AcaciaCursorIcon::Wait => CursorIcon::Wait,
        AcaciaCursorIcon::Progress => CursorIcon::Progress,
        AcaciaCursorIcon::Help => CursorIcon::Help,
        AcaciaCursorIcon::EwResize => CursorIcon::EwResize,
        AcaciaCursorIcon::NsResize => CursorIcon::NsResize,
        AcaciaCursorIcon::NeswResize => CursorIcon::NeswResize,
        AcaciaCursorIcon::NwseResize => CursorIcon::NwseResize,
        AcaciaCursorIcon::ColResize => CursorIcon::ColResize,
        AcaciaCursorIcon::RowResize => CursorIcon::RowResize,
        _ => CursorIcon::Default,
    }
}

/// Why the active platform/display backend has no per-window runtime icons
/// via `winit::window::Window::set_window_icon`, or `None` where it has them.
pub(super) fn window_icon_unsupported(window: &winit::window::Window) -> Option<&'static str> {
    let _ = window;
    #[cfg(target_os = "windows")]
    {
        None
    }
    #[cfg(target_os = "macos")]
    {
        Some("macOS uses the application bundle icon rather than per-window runtime icons")
    }
    #[cfg(target_arch = "wasm32")]
    {
        Some("web browsers do not support per-window runtime icons")
    }
    #[cfg(any(target_os = "ios", target_os = "android"))]
    {
        Some("mobile platforms do not support runtime window icons")
    }
    #[cfg(target_os = "linux")]
    {
        use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
        if window
            .display_handle()
            .is_ok_and(|display| matches!(display.as_raw(), RawDisplayHandle::Wayland(_)))
        {
            Some("Wayland does not support per-window runtime icons")
        } else {
            None
        }
    }
    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "linux",
        target_os = "ios",
        target_os = "android",
        target_arch = "wasm32",
    )))]
    {
        Some("this platform does not support per-window runtime icons")
    }
}
