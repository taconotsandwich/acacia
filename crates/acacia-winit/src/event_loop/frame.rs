impl AcaciaApp {
    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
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
        let due = self
            .web_hidden_frame_delay()
            .is_none_or(|delay| delay.is_zero());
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
        let frame_started = tracing::enabled!(target: "acacia_winit::frame", tracing::Level::TRACE)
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
                self.web_last_frame_start = surface_work::web_now();
            }
        }

        let frame_delta = if execution.updates() {
            self.app.world.get_resource_mut::<Time>().map(|time| {
                time.update_before_schedule();
                time.delta_secs()
            })
        } else {
            None
        };
        if let (Some(dt), Some(fs)) = (
            frame_delta,
            self.app.world.get_resource_mut::<FixedTimestep>(),
        ) {
            fs.delta_secs = dt;
        }

        if execution.updates() {
            let waits: Vec<_> = self
                .surface_work
                .iter()
                .map(|(id, work)| (*id, work.wait_seconds()))
                .collect();
            for (id, seconds) in waits {
                self.update_window_state(id, |state| state.presentation_wait_seconds = seconds);
            }
            self.advance_window_input_frames();
            self.route_menu_shortcuts();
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
        };
        if !crate::window_input::run_frame_steps(&mut steps, execution.updates()) {
            return;
        }

        #[cfg(not(target_os = "ios"))]
        if requested_exit_code(&self.app).is_some() {
            event_loop.exit();
        } else {
            #[cfg(target_arch = "wasm32")]
            if self.has_frame_work() {
                if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
                    window.request_redraw();
                }
            }
        }
    }

    /// Carry out the queued window commands, the first `queued_between_frames`
    /// of which were queued between frames rather than by the frame that just
    /// ran: those waited for the end of a frame they had nothing to do with,
    /// so whatever queued them should queue them from an update instead.
    fn process_window_commands(
        &mut self,
        event_loop: &ActiveEventLoop,
        queued_between_frames: usize,
    ) {
        let mut drained = std::mem::take(&mut self.window_command_scratch);
        {
            let Some(cmds) = self.app.world.get_resource_mut::<WindowCommands>() else {
                drained.clear();
                self.window_command_scratch = drained;
                return;
            };
            drain_window_commands_into_scratch(cmds, &mut drained);
        }
        debug_assert!(
            queued_between_frames == 0,
            "window commands queued between frames waited for the end of the next one: {:?}",
            &drained[..queued_between_frames.min(drained.len())],
        );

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
                    if let Some(window) = self.windows.get(&id) {
                        window.set_min_inner_size(size.map(|[width, height]| {
                            winit::dpi::LogicalSize::new(width.max(1), height.max(1))
                        }));
                    }
                }
                WindowCommand::SetMaximized { id, maximized } => {
                    if let Some(window) = self.windows.get(&id) {
                        window.set_maximized(maximized);
                    }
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
                            if let Err(err) = surface.set_present_mode(&gpu, vsync) {
                                eprintln!(
                                    "failed to update present mode for window {}: {err}",
                                    id.0
                                );
                            }
                        }
                    }
                    self.update_window_state(id, |state| state.vsync = vsync);
                    self.surface_work.entry(id).or_default().reconfigured();
                    self.request_frame();
                }
                WindowCommand::SetCursorVisible { id, .. }
                | WindowCommand::SetCursorGrab { id, .. }
                | WindowCommand::SetCursorIcon { id, .. } => self.apply_pointer_command(id, &cmd),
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
            }
        }
        self.window_command_scratch = drained;
    }

    /// Takes a frame from every window surface that has render work, the
    /// primary first, and imports each one as that window's render target.
    fn acquire_window_frames(&mut self) -> Vec<WindowFrame> {
        let ids: Vec<_> = self
            .surfaces
            .keys()
            .copied()
            .filter(|id| self.surface_work.get(id).is_some_and(SurfaceWork::runnable))
            .collect();
        let mut frames = Vec::with_capacity(ids.len());
        for id in ids {
            let waker = self.surface_waker(id);
            let Some(surface) = self.surfaces.get(&id) else {
                continue;
            };
            let format = surface.format();
            let frame = match surface.acquire(&waker) {
                Ok(Poll::Ready(frame)) => frame,
                Ok(Poll::Pending) => {
                    self.surface_work.entry(id).or_default().waiting = true;
                    continue;
                }
                Err(err) => {
                    eprintln!("failed to acquire surface frame for window {}: {err}", id.0);
                    self.recover_surface(id, &err);
                    continue;
                }
            };
            self.surface_work.entry(id).or_default().waiting = false;
            // The image keeps the surface's configured extent until the resize
            // event reconfigures it, so the target takes the image's size, not
            // the window's, or the frame's attachments disagree with it.
            let extent = frame.texture.size();
            let width = extent.width.max(1);
            let height = extent.height.max(1);
            let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() else {
                if let Err(err) = Surface::present(frame) {
                    eprintln!("failed to present surface frame for window {}: {err}", id.0);
                } else {
                    self.surface_work.entry(id).or_default().presented();
                }
                continue;
            };
            let texture = textures.import_external(
                &frame.texture,
                format,
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                1,
            );
            #[cfg(not(all(not(target_arch = "wasm32"), feature = "frame-capture")))]
            frame.schedule_present_with_submission();
            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
            if id != PRIMARY_WINDOW_ID
                || self
                    .capture
                    .as_ref()
                    .is_none_or(|capture| !capture.needs_readback())
            {
                frame.schedule_present_with_submission();
            }
            frames.push(WindowFrame {
                id,
                frame,
                target: FrameTarget::imported(
                    FrameTargetKind::Swapchain,
                    texture,
                    width,
                    height,
                    format,
                ),
            });
        }
        frames
    }

    /// Brings back a window surface that gave no frame, as wgpu documents for
    /// each acquire error, and keeps the window's demand for one more frame
    /// so it presents without waiting for input.
    fn recover_surface(&mut self, id: AcaciaWindowId, err: &acacia_gpu::GpuError) {
        let recovery = SurfaceRecovery::for_issue(err.surface_issue());
        match recovery {
            SurfaceRecovery::Reconfigure => {
                let size = self.frame_target_size(id);
                if let (Some(gpu), Some(surface)) = (
                    self.app.world.get_resource::<GpuDevice>(),
                    self.surfaces.get_mut(&id),
                ) {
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
        tracing::trace!(target: "acacia_winit::frame", window = id.0, ?recovery,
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
                acacia_render::render_pipeline_system(&mut self.app.world);
            }
        }
        self.app
            .world
            .insert_resource(CurrentRenderWindow(PRIMARY_WINDOW_ID));
        rendered
    }

    fn present_window_frame(&mut self, window_frame: WindowFrame, event_loop: &ActiveEventLoop) {
        let WindowFrame { id, frame, .. } = window_frame;
        #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
        let exit_after_capture = id == PRIMARY_WINDOW_ID && self.capture_frame(&frame);
        #[cfg(not(all(not(target_arch = "wasm32"), feature = "frame-capture")))]
        let _ = event_loop;

        if let Err(err) = Surface::present(frame) {
            eprintln!("failed to present surface frame for window {}: {err}", id.0);
        } else {
            self.surface_work.entry(id).or_default().presented();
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
        if let Some(state) = self.host.app.world.get_resource_mut::<WindowState>() {
            state.resized = false;
        }
        if let Some(windows) = self.host.app.world.get_resource_mut::<Windows>() {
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

        let frames = if self.execution.renders() {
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
            if let Some(textures) = host.app.world.get_resource_mut::<TextureStore>() {
                for frame in &frames {
                    let _ = textures.remove_imported(frame.target.texture);
                }
            }
            host.app.world.remove_resource::<FrameTarget>();
        }
        (frames, failed)
    }

    fn present(&mut self, (frames, failed): Self::Drawn) -> bool {
        for frame in frames {
            self.host.present_window_frame(frame, self.event_loop);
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
        self.host.sync_native_contexts();
        self.host.apply_cursor_state();
    }
}

/// A window's surface frame, imported as its render target until presented.
struct WindowFrame {
    id: AcaciaWindowId,
    frame: SurfaceFrame,
    target: FrameTarget,
}

/// The platform shape winit draws for one of the engine's cursor icons.
///
/// `Hidden` never reaches here: hiding the pointer is a visibility call, not a
/// shape, so the caller handles it before asking for one.
fn winit_cursor_icon(icon: WindowCursorIcon) -> CursorIcon {
    match icon {
        WindowCursorIcon::Default | WindowCursorIcon::Hidden => CursorIcon::Default,
        WindowCursorIcon::Pointer => CursorIcon::Pointer,
        WindowCursorIcon::Text => CursorIcon::Text,
        WindowCursorIcon::Crosshair => CursorIcon::Crosshair,
        WindowCursorIcon::Move => CursorIcon::Move,
        WindowCursorIcon::Grab => CursorIcon::Grab,
        WindowCursorIcon::Grabbing => CursorIcon::Grabbing,
        WindowCursorIcon::NotAllowed => CursorIcon::NotAllowed,
        WindowCursorIcon::Wait => CursorIcon::Wait,
        WindowCursorIcon::Progress => CursorIcon::Progress,
        WindowCursorIcon::Help => CursorIcon::Help,
        WindowCursorIcon::EwResize => CursorIcon::EwResize,
        WindowCursorIcon::NsResize => CursorIcon::NsResize,
        WindowCursorIcon::NeswResize => CursorIcon::NeswResize,
        WindowCursorIcon::NwseResize => CursorIcon::NwseResize,
        WindowCursorIcon::ColResize => CursorIcon::ColResize,
        WindowCursorIcon::RowResize => CursorIcon::RowResize,
    }
}
