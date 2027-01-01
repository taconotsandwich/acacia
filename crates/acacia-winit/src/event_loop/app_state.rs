use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
#[cfg(target_arch = "wasm32")]
use std::rc::Rc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
use std::task::Waker;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

use acacia_app::{ApplicationFocus, ApplicationLifecycle, FrameDemand, FrameExecution, PlayerSettings};
use acacia_core::WindowId as AcaciaWindowId;
use acacia_ecs::World;
#[cfg(target_arch = "wasm32")]
use acacia_gpu::surface::Surface;
use acacia_input_core::control_path::InputDeviceId;
use acacia_input_core::provider::QueuedInputEvent;
#[cfg(not(target_arch = "wasm32"))]
use acacia_input_core::raw::touch::MAX_FINGERS;
use acacia_input_core::types::InputValue;
use acacia_window::{
    PRIMARY_WINDOW_ID, WindowDescriptor, WindowEventKind, WindowEvents, WindowInputFrames, WindowState,
    WindowTextEvent, Windows,
};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::EventLoopProxy;

#[cfg(not(target_arch = "wasm32"))]
use super::frame_timing::{idle_control_flow, native_frame_due, native_frame_interval, vsynced};
use super::input::{SharedInputQueue, is_text_input};
#[cfg(target_os = "ios")]
use super::ios_scene;
#[cfg(target_os = "macos")]
use super::menu;
use super::surface_work::{self, SurfaceWork};
use super::{AcaciaApp, AcaciaEvent, AppOwner, pointer_conventions};

impl AcaciaApp {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn new(
        app: AppOwner,
        input_queue: SharedInputQueue,
        input_enabled: bool,
        event_proxy: EventLoopProxy<AcaciaEvent>,
    ) -> Self {
        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
        let frame_timing_report = app
            .world
            .get_resource::<acacia_app::LaunchValues>()
            .as_deref()
            .and_then(crate::frame_timing_report::FrameTimingReport::from_launch_values);
        Self {
            #[cfg(target_os = "macos")]
            native_menu: menu::NativeMenu::new(event_proxy.clone()),
            #[cfg(target_os = "macos")]
            macos_dark_app_appearance: false,
            app,
            #[cfg(target_os = "ios")]
            scene_state: ios_scene::SceneState::default(),
            #[cfg(target_os = "ios")]
            scene_key_window: None,
            #[cfg(target_os = "ios")]
            ios_lifecycle: ios_scene::IosLifecycleGate::default(),
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            clipboard: None,
            windows: BTreeMap::new(),
            native_window_ids: HashMap::new(),
            surfaces: BTreeMap::new(),
            surface_work: BTreeMap::new(),
            event_reported: Cell::new(false),
            event_proxy: Some(event_proxy),
            input_queue,
            input_enabled,
            window_command_scratch: Vec::new(),
            window_event_scratch: Vec::new(),
            candidate_areas: BTreeMap::new(),
            keyboard_modifiers: BTreeMap::new(),
            #[cfg(feature = "accessibility")]
            accessibility: BTreeMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            last_frame_start: None,
            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
            capture: crate::capture::FrameCapture::from_env(),
            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
            frame_timing_report,
            #[cfg(not(target_arch = "wasm32"))]
            touch_slots: [None; MAX_FINGERS],
            #[cfg(any(not(target_arch = "wasm32"), test))]
            touch_positions: [[0.0; 2]; MAX_FINGERS],
            #[cfg(target_arch = "wasm32")]
            canvas: None,
            #[cfg(target_arch = "wasm32")]
            pending_primary_surface: None,
            #[cfg(target_arch = "wasm32")]
            web_input_bridge: None,
            #[cfg(target_arch = "wasm32")]
            web_motion_sensors: None,
            #[cfg(target_os = "windows")]
            windows_pen_hooks: BTreeMap::new(),
            #[cfg(target_os = "ios")]
            ios_pen_hooks: BTreeMap::new(),
            #[cfg(target_arch = "wasm32")]
            web_frame_pump: None,
            #[cfg(target_arch = "wasm32")]
            web_frame_gate: Rc::new(Cell::new(false)),
            #[cfg(target_arch = "wasm32")]
            web_last_frame_start: None,
            #[cfg(all(target_os = "linux", any(feature = "x11", feature = "wayland")))]
            key_labels: None,
            pointer_conventions: pointer_conventions::PointerConventions::default(),
            monitors: super::monitors::ListedMonitors::default(),
            screen_awake: super::screen_awake::ScreenAwakeTracker::default(),
            screen: super::screen::ScreenTracker::default(),
            warned_window_icon_unsupported: false,
        }
    }

    #[cfg(test)]
    pub(super) fn new_for_test(
        app: acacia_app::App,
        backend: impl super::screen_awake::ScreenAwakeBackend + 'static,
    ) -> Self {
        Self {
            #[cfg(target_os = "macos")]
            native_menu: menu::NativeMenu::default(),
            #[cfg(target_os = "macos")]
            macos_dark_app_appearance: false,
            app: AppOwner::new(app),
            #[cfg(target_os = "ios")]
            scene_state: ios_scene::SceneState::default(),
            #[cfg(target_os = "ios")]
            scene_key_window: None,
            #[cfg(target_os = "ios")]
            ios_lifecycle: ios_scene::IosLifecycleGate::default(),
            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            clipboard: None,
            windows: BTreeMap::new(),
            native_window_ids: HashMap::new(),
            surfaces: BTreeMap::new(),
            surface_work: BTreeMap::new(),
            event_reported: Cell::new(false),
            event_proxy: None,
            input_queue: std::sync::Arc::new(std::sync::Mutex::new(super::input::WinitInputQueue::default())),
            input_enabled: false,
            window_command_scratch: Vec::new(),
            window_event_scratch: Vec::new(),
            candidate_areas: BTreeMap::new(),
            keyboard_modifiers: BTreeMap::new(),
            #[cfg(feature = "accessibility")]
            accessibility: BTreeMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            last_frame_start: None,
            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
            capture: None,
            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-timing"))]
            frame_timing_report: None,
            #[cfg(not(target_arch = "wasm32"))]
            touch_slots: [None; MAX_FINGERS],
            #[cfg(any(not(target_arch = "wasm32"), test))]
            touch_positions: [[0.0; 2]; MAX_FINGERS],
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
            #[cfg(target_arch = "wasm32")]
            web_last_frame_start: None,
            #[cfg(target_os = "windows")]
            windows_pen_hooks: BTreeMap::new(),
            #[cfg(target_os = "ios")]
            ios_pen_hooks: BTreeMap::new(),
            #[cfg(all(target_os = "linux", any(feature = "x11", feature = "wayland")))]
            key_labels: None,
            pointer_conventions: pointer_conventions::PointerConventions::default(),
            monitors: super::monitors::ListedMonitors::default(),
            screen_awake: super::screen_awake::ScreenAwakeTracker::with_backend(backend),
            screen: super::screen::ScreenTracker::default(),
            warned_window_icon_unsupported: false,
        }
    }

    /// Give the keep-screen-awake and screen backends the activity they act
    /// on. An app run without one keeps the backends of a platform that has
    /// neither.
    #[cfg(target_os = "android")]
    pub(super) fn connect_android(&mut self, app: &winit::platform::android::activity::AndroidApp) {
        self.screen_awake = super::screen_awake::ScreenAwakeTracker::with_backend(
            super::screen_awake::ActivityScreenAwake::new(app.clone()),
        );
        self.screen = super::screen::ScreenTracker::with_backend(super::screen::ActivityScreen::new(app.clone()));
    }

    pub(super) fn event_proxy(&self) -> &EventLoopProxy<AcaciaEvent> {
        self.event_proxy.as_ref().expect("event loop proxy present")
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn new_with_canvas(
        app: AppOwner,
        input_queue: SharedInputQueue,
        input_enabled: bool,
        canvas: web_sys::HtmlCanvasElement,
        primary_surface: Surface,
        event_proxy: EventLoopProxy<AcaciaEvent>,
    ) -> Self {
        Self {
            app,
            windows: BTreeMap::new(),
            native_window_ids: HashMap::new(),
            surfaces: BTreeMap::new(),
            surface_work: BTreeMap::new(),
            event_reported: Cell::new(false),
            event_proxy: Some(event_proxy),
            input_queue,
            input_enabled,
            window_command_scratch: Vec::new(),
            window_event_scratch: Vec::new(),
            candidate_areas: BTreeMap::new(),
            keyboard_modifiers: BTreeMap::new(),
            #[cfg(feature = "accessibility")]
            accessibility: BTreeMap::new(),
            canvas: Some(canvas),
            pending_primary_surface: Some(primary_surface),
            web_input_bridge: None,
            web_motion_sensors: None,
            web_frame_pump: None,
            web_frame_gate: Rc::new(Cell::new(false)),
            web_last_frame_start: None,
            pointer_conventions: pointer_conventions::PointerConventions::default(),
            monitors: super::monitors::ListedMonitors::default(),
            screen_awake: super::screen_awake::ScreenAwakeTracker::default(),
            screen: super::screen::ScreenTracker::default(),
            warned_window_icon_unsupported: false,
        }
    }

    pub(super) fn player_config(&self) -> PlayerSettings {
        self.app
            .world
            .get_resource::<PlayerSettings>()
            .map(|config| config.clone())
            .unwrap_or_default()
    }

    pub(super) fn has_frame_work(&self) -> bool {
        let demand = self.app.world.resource::<FrameDemand>();
        demand.has_update_work() || demand.has_render_work() || self.surface_work.values().any(SurfaceWork::runnable)
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn has_render_work(&self) -> bool {
        self.app.world.resource::<FrameDemand>().has_render_work()
    }

    /// Time until the next update-only frame of a hidden page, or `None` while
    /// the primary canvas can be shown or there is nothing to update. A hidden
    /// page gets no animation frames, so the event loop times these frames
    /// itself: at the configured frame rate, or at the 60 Hz a vsynced native
    /// window falls back to when the display rate is unknown.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn web_hidden_frame_delay(&self) -> Option<std::time::Duration> {
        let hidden = self
            .surface_work
            .get(&PRIMARY_WINDOW_ID)
            .is_some_and(|work| !work.available());
        if !hidden || !self.app.world.resource::<FrameDemand>().has_update_work() {
            return None;
        }
        let rate = self.player_config().target_frame_rate;
        let interval = if rate > 0 { 1.0 / f64::from(rate) } else { 1.0 / 60.0 };
        let elapsed = self
            .web_last_frame_start
            .zip(surface_work::web_now())
            .map_or(interval, |(start, now)| now - start);
        Some(std::time::Duration::from_secs_f64((interval - elapsed).max(0.0)))
    }

    pub(super) fn take_frame_execution(&mut self) -> Option<FrameExecution> {
        for id in self.surfaces.keys() {
            self.surface_work.entry(*id).or_default();
        }
        self.refresh_content_readiness();
        self.request_changed_windows();
        let mut work = self.app.world.resource::<FrameDemand>().take_work();
        work.render |= surface_work::redraws_scene(work, self.event_reported.take(), &self.app.world);
        surface_work::select_work(work, &mut self.surface_work)
    }

    /// Ask for the windows whose content was reported changed.
    pub(super) fn request_changed_windows(&mut self) {
        let asked = self.app.world.resource::<FrameDemand>().take_window_renders();
        if !asked.is_empty() {
            let draws_scene = acacia_render::draws_scene(&self.app.world);
            surface_work::request_windows(&asked, draws_scene, &mut self.surface_work);
        }
    }

    pub(super) fn refresh_content_readiness(&mut self) {
        surface_work::refresh_content_readiness(&self.app.world, &mut self.surface_work);
    }

    pub(super) fn surface_waker(&self, id: AcaciaWindowId) -> Waker {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Waker::from(Arc::new(surface_work::SurfaceWake {
                proxy: self.event_proxy().clone(),
                id,
            }))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = id;
            Waker::noop().clone()
        }
    }

    pub(super) fn request_frame(&self) {
        self.app.world.resource::<FrameDemand>().request_frame();
    }

    /// Ask for the update that reads what the platform just reported. The UI
    /// asks for the windows that update changes, and a scene is drawn again.
    pub(super) fn request_event_update(&self) {
        self.event_reported.set(true);
        self.app.world.resource::<FrameDemand>().request_update();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn native_frame_interval(&self) -> Option<Duration> {
        let config = self.player_config();
        let vsync = self.primary_window_vsync().unwrap_or(vsynced(config.present_mode));
        native_frame_interval(
            config.target_frame_rate,
            vsync,
            self.primary_monitor_refresh_rate_millihertz(),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn native_idle_control_flow(&self) -> winit::event_loop::ControlFlow {
        idle_control_flow(
            Instant::now(),
            self.app.world.resource::<FrameDemand>().time_until_timed_update(),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn native_frame_due(&self) -> bool {
        native_frame_due(self.last_frame_start, Instant::now(), self.native_frame_interval())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn primary_window_vsync(&self) -> Option<bool> {
        let windows = self.app.world.get_resource::<Windows>();
        let listed = windows.as_deref().and_then(|windows| windows.get(PRIMARY_WINDOW_ID));
        let primary = self.app.world.get_resource::<WindowState>();
        let state = listed.or(primary.as_deref());
        state.map(|state| vsynced(state.present_mode))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn primary_monitor_refresh_rate_millihertz(&self) -> Option<u32> {
        self.windows
            .get(&PRIMARY_WINDOW_ID)
            .and_then(|window| window.current_monitor())
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .filter(|refresh_rate| *refresh_rate > 0)
    }

    /// Queue one raw control directly. Pointer and keyboard facts reach
    /// gameplay through the window input frames instead; this remains for the
    /// native touch contacts, which the web build routes through its own
    /// pointer listeners.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) fn push_input(&self, control_path: &'static str, value: InputValue) {
        if !self.input_enabled {
            return;
        }
        self.request_event_update();
        let event = QueuedInputEvent {
            device_id: InputDeviceId(0),
            control_path: control_path.into(),
            value,
        };
        self.input_queue
            .lock()
            .expect("input queue lock poisoned")
            .push_control(event);
    }

    /// Report text the platform committed to `id` as that window's own text
    /// fact, in the order it arrived; control characters are key edges rather
    /// than text. It is kept whatever the window's text-input request says.
    /// A press that focuses a field turns the request on in the frame that
    /// handles the press, and the platform starts capturing only once that
    /// frame's window commands are carried out; keys typed after the press,
    /// before that frame starts or while it runs, come in before the request
    /// is on. The UI reads the text after the press that came before it;
    /// gameplay hears it only while the window asks for text (see
    /// `advance_window_input_frames`).
    pub(super) fn push_text(&mut self, id: AcaciaWindowId, text: &str, event: fn(String) -> WindowTextEvent) {
        if !is_text_input(text) {
            return;
        }
        self.push_window_event(id, WindowEventKind::Text(event(text.to_owned())));
    }

    /// Tell the platform what `id` captures: whether its input method may open,
    /// and where its candidate window belongs. Reapplied whenever focus, the
    /// standing text-input request, or the candidate rectangle changes, so a
    /// window that loses focus stops capturing and drops its candidate window.
    /// The window's state records whether the platform's own on-screen
    /// keyboard shows, so the engine UI's keyboard stays closed while it does.
    pub(super) fn apply_text_capture(&mut self, id: AcaciaWindowId) {
        let capture = crate::window_input::text_capture_for(
            self.window_focused(id),
            self.window_text_input_enabled(id),
            self.candidate_areas.get(&id).copied(),
            crate::window_input::SOFT_KEYBOARD,
        );
        let ime_purpose = match self.window_text_input_purpose(id) {
            acacia_input_core::raw::TextInputPurpose::Password => winit::window::ImePurpose::Password,
            _ => winit::window::ImePurpose::Normal,
        };
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        window.set_ime_allowed(capture.ime_allowed);
        window.set_ime_purpose(ime_purpose);
        if let Some(area) = capture.candidate_area {
            window.set_ime_cursor_area(
                PhysicalPosition::new(area.x(), area.y()),
                PhysicalSize::new(area.width(), area.height()),
            );
        }
        self.update_window_state(id, |state| {
            state.native_touch_osk_active = capture.soft_keyboard_shown;
        });
    }

    pub(super) fn window_focused(&self, id: AcaciaWindowId) -> bool {
        self.app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| windows.get(id).map(|state| state.focused))
            .unwrap_or(false)
    }

    pub(super) fn window_text_input_enabled(&self, id: AcaciaWindowId) -> bool {
        window_text_input_enabled_in_world(&self.app.world, id)
    }

    fn window_text_input_purpose(&self, id: AcaciaWindowId) -> acacia_input_core::raw::TextInputPurpose {
        self.app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| windows.get(id).map(|state| state.text_input_purpose))
            .or_else(|| {
                (id == PRIMARY_WINDOW_ID)
                    .then(|| self.app.world.get_resource::<WindowState>())
                    .flatten()
                    .map(|state| state.text_input_purpose)
            })
            .unwrap_or_default()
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
                .map(|state| state.clone())
                .unwrap_or_default();
            self.app.world.insert_resource(Windows::from_primary(primary));
        }
        if self.app.world.get_resource::<WindowEvents>().is_none() {
            self.app.world.insert_resource(WindowEvents::default());
        }
        if self.app.world.get_resource::<WindowInputFrames>().is_none() {
            self.app.world.insert_resource(WindowInputFrames::default());
        }
    }

    /// Fold the backend events that arrived since the previous frame into each
    /// window's retained input frame, then replay the primary window's frame as
    /// gameplay raw input and text.
    ///
    /// Runs once per update frame, before the schedule: UI routing and gameplay
    /// input read the same per-window facts, produced once by the backend.
    pub(super) fn advance_window_input_frames(&mut self) {
        self.ensure_window_resources();
        let gameplay_text = self.window_text_input_enabled(PRIMARY_WINDOW_ID);
        let mut drained = std::mem::take(&mut self.window_event_scratch);
        drained.clear();
        if let Some(mut events) = self.app.world.get_resource_mut::<WindowEvents>() {
            drained.append(&mut events.queue);
        }

        let scale_factor = self
            .app
            .world
            .get_resource::<WindowState>()
            .map_or(1.0, |state| state.scale_factor);
        let double_click = self.pointer_conventions.double_click(scale_factor);
        if let Some(mut frames) = self.app.world.get_resource_mut::<WindowInputFrames>() {
            frames.begin_frame();
            frames.set_double_click(double_click);
            for event in &drained {
                frames.ingest(event);
            }
            if self.input_enabled
                && let Some(frame) = frames.get(PRIMARY_WINDOW_ID)
            {
                let mut queue = self.input_queue.lock().expect("input queue lock poisoned");
                crate::window_input::adapt_gameplay_input(frame, |event| {
                    queue.push_control(event);
                });
                crate::window_input::adapt_gameplay_text(frame, gameplay_text, |event| {
                    queue.push_text(event);
                });
            }
        }

        drained.clear();
        self.window_event_scratch = drained;
    }

    pub(super) fn update_window_state(&mut self, id: AcaciaWindowId, mut update: impl FnMut(&mut WindowState)) {
        self.ensure_window_resources();
        let primary = self
            .app
            .world
            .get_resource::<Windows>()
            .map(|windows| windows.primary)
            .unwrap_or(PRIMARY_WINDOW_ID);

        if let Some(mut windows) = self.app.world.get_resource_mut::<Windows>() {
            if windows.get(id).is_none() {
                windows.insert(WindowState::from_descriptor_for(id, &WindowDescriptor::default()));
            }
            if let Some(state) = windows.get_mut(id) {
                update(state);
            }
        }

        if id == primary {
            if self.app.world.get_resource::<WindowState>().is_none() {
                self.app.world.insert_resource(WindowState::default());
            }
            if let Some(mut state) = self.app.world.get_resource_mut::<WindowState>() {
                update(&mut state);
            }
        }

        sync_application_focus(&mut self.app.world);
    }

    pub(super) fn push_window_event(&mut self, id: AcaciaWindowId, kind: WindowEventKind) {
        self.ensure_window_resources();
        self.request_event_update();
        if let Some(mut events) = self.app.world.get_resource_mut::<WindowEvents>() {
            events.push(id, kind);
        }
    }

    pub(super) fn report_window_focus(&mut self, id: AcaciaWindowId, focused: bool) {
        self.update_window_state(id, |state| state.focused = focused);
        self.push_window_event(id, WindowEventKind::Focused(focused));
        self.apply_text_capture(id);
    }

    pub(super) fn ensure_window_state_from_descriptor(&mut self, id: AcaciaWindowId, descriptor: &WindowDescriptor) {
        self.ensure_window_resources();
        if let Some(mut windows) = self.app.world.get_resource_mut::<Windows>()
            && !windows.contains(id)
        {
            windows.insert(WindowState::from_descriptor_for(id, descriptor));
        }
        sync_application_focus(&mut self.app.world);
    }
}

/// Re-derive application focus from the per-window states.
///
/// Winit only ever reports focus per window, so the application-level value is
/// the fold: focused while any window is. Every path that creates, removes, or
/// re-focuses a window funnels through here, so the resource can never drift
/// from `Windows` - and because it is a fold, focus moving from one window of
/// this application to another never dips it, which is exactly why that move is
/// not an application-level focus change.
pub(super) fn sync_application_focus(world: &mut World) {
    let focused = world
        .get_resource::<Windows>()
        .is_some_and(|windows| windows.any_focused());
    if let Some(mut focus) = world.get_resource_mut::<ApplicationFocus>() {
        focus.set_focused(focused);
    } else {
        let mut focus = ApplicationFocus::default();
        focus.set_focused(focused);
        world.insert_resource(focus);
    }
}

/// Record what the platform said about the application's lifecycle: `change`
/// edits the [`ApplicationLifecycle`] resource, inserted first if the app has
/// none. An update is requested so the scripting hosts deliver the change while
/// the platform still lets the application run, though nothing is drawn.
pub(super) fn report_application_lifecycle(world: &mut World, change: impl FnOnce(&mut ApplicationLifecycle)) {
    if world.get_resource::<ApplicationLifecycle>().is_none() {
        world.insert_resource(ApplicationLifecycle::default());
    }
    change(&mut world.resource_mut::<ApplicationLifecycle>());
    if let Some(demand) = world.get_resource::<FrameDemand>() {
        demand.request_update();
    }
}

/// Consume pending update demand for an unrendered lifecycle step without
/// discarding render demand: any pending global render request moves onto the
/// open windows (or stays armed when no window exists yet).
#[cfg(any(target_os = "ios", test))]
pub(super) fn consume_lifecycle_update_demand(
    world: &World,
    event_reported: bool,
    surface_work: &mut BTreeMap<AcaciaWindowId, SurfaceWork>,
) {
    let Some(demand) = world.get_resource::<FrameDemand>() else {
        return;
    };
    let work = demand.take_work();
    let preserve_render = work.render || surface_work::redraws_scene(work, event_reported, world);
    if preserve_render {
        if surface_work.is_empty() {
            demand.request_render();
        } else {
            for state in surface_work.values_mut() {
                state.request();
            }
        }
    }
}

/// Run one update-only step and end the unrendered frame so lifecycle signals
/// reach observers without touching any GPU surface or render phase.
#[cfg(any(target_os = "ios", test))]
pub(super) fn run_unrendered_lifecycle_step(
    app: &mut acacia_app::App,
    event_reported: bool,
    surface_work: &mut BTreeMap<AcaciaWindowId, SurfaceWork>,
) {
    consume_lifecycle_update_demand(&app.world, event_reported, surface_work);
    let frame_delta = app.world.get_resource_mut::<acacia_app::Time>().map(|mut time| {
        acacia_app::engine::TimeState::of_mut(&mut time).update_before_schedule();
        time.delta_secs()
    });
    if let (Some(dt), Some(mut fs)) = (frame_delta, app.world.get_resource_mut::<acacia_ecs::FixedTimestep>()) {
        fs.delta_secs = dt;
    }
    app.run_frame(FrameExecution::UpdateOnly);
    if let Some(mut state) = app.world.get_resource_mut::<WindowState>() {
        state.resized = false;
    }
    if let Some(mut windows) = app.world.get_resource_mut::<Windows>() {
        for state in windows.states.values_mut() {
            state.resized = false;
        }
    }
    app.end_unrendered_frame();
}

pub(super) fn window_text_input_enabled_in_world(world: &World, id: AcaciaWindowId) -> bool {
    world
        .get_resource::<Windows>()
        .and_then(|windows| windows.get(id).map(|state| state.text_input_enabled))
        .or_else(|| {
            (id == PRIMARY_WINDOW_ID)
                .then(|| world.get_resource::<WindowState>())
                .flatten()
                .map(|state| state.text_input_enabled)
        })
        .unwrap_or(false)
}
