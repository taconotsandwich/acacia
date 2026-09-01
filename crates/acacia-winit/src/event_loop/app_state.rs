impl AcaciaApp {
    #[cfg(not(target_arch = "wasm32"))]
    fn new(
        app: AppOwner,
        input_queue: Arc<Mutex<Vec<RawInputEvent>>>,
        input_enabled: bool,
        event_proxy: EventLoopProxy<AcaciaEvent>,
    ) -> Self {
        Self {
            app,
            windows: BTreeMap::new(),
            native_window_ids: HashMap::new(),
            surfaces: BTreeMap::new(),
            event_proxy,
            input_queue,
            input_enabled,
            window_command_scratch: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            last_frame_start: None,
            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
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
            event_proxy,
            input_queue,
            input_enabled,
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
            .map(|config| config.clone())
            .unwrap_or_default()
    }

    fn has_frame_work(&self) -> bool {
        self.app
            .world
            .get_resource::<FrameDemand>()
            .map(|demand| demand.has_update_work() || demand.has_render_work())
            .unwrap_or(true)
    }

    fn has_render_work(&self) -> bool {
        self.app
            .world
            .get_resource::<FrameDemand>()
            .map(|demand| demand.has_render_work())
            .unwrap_or(true)
    }

    fn take_frame_execution(&self) -> Option<FrameExecution> {
        let Some(demand) = self.app.world.get_resource::<FrameDemand>() else {
            return Some(FrameExecution::UpdateAndRender);
        };
        execution_for_work(demand.take_work())
    }

    fn request_frame(&self) {
        if let Some(demand) = self.app.world.get_resource::<FrameDemand>() {
            demand.request_frame();
        }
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
            .and_then(|windows| windows.get(PRIMARY_WINDOW_ID).map(|state| state.vsync))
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
            .and_then(|windows| windows.get(PRIMARY_WINDOW_ID).map(|state| state.minimized))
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
        if !self.input_enabled {
            return;
        }
        self.request_frame();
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
            .and_then(|windows| windows.get(id).map(|state| state.text_input_enabled))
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
                .map(|state| state.clone())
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

        sync_application_focus(&mut self.app.world);
    }

    fn push_window_event(&mut self, id: AcaciaWindowId, kind: WindowEventKind) {
        self.ensure_window_resources();
        self.request_frame();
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
fn sync_application_focus(world: &mut World) {
    let focused = world
        .get_resource::<Windows>()
        .is_some_and(|windows| windows.any_focused());
    if let Some(focus) = world.get_resource_mut::<ApplicationFocus>() {
        focus.set_focused(focused);
    } else {
        let mut focus = ApplicationFocus::default();
        focus.set_focused(focused);
        world.insert_resource(focus);
    }
}
