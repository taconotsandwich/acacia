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
        } else if self
            .surface_work
            .get(&PRIMARY_WINDOW_ID)
            .is_some_and(SurfaceWork::runnable)
        {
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
            if let Some(ws) = self.app.world.get_resource_mut::<WindowState>() {
                ws.resized = false;
            }
            if let Some(windows) = self.app.world.get_resource_mut::<Windows>() {
                for state in windows.states.values_mut() {
                    state.resized = false;
                }
            }
            self.advance_window_input_frames();
        }

        self.process_window_commands(event_loop);
        self.apply_cursor_state();

        // Simulation/input are independent of native drawable availability.
        // Only render schedules require an imported swapchain target.
        if execution.updates() {
            #[cfg(not(target_arch = "wasm32"))]
            self.app.run_frame(FrameExecution::UpdateOnly);
            #[cfg(target_arch = "wasm32")]
            if let Err(err) = self.app.run_frame_guarded(FrameExecution::UpdateOnly) {
                set_web_runtime_error(format!("Acacia runtime update failed: {}", err.message));
                event_loop.exit();
                return;
            }
        }

        #[cfg(target_arch = "wasm32")]
        self.sync_primary_canvas_backing_size();

        let acquired_frame = if execution.renders() {
            let waker = self.surface_waker(PRIMARY_WINDOW_ID);
            if let Some(surface) = self.surfaces.get(&PRIMARY_WINDOW_ID) {
                match surface.acquire(&waker) {
                    Ok(Poll::Ready(frame)) => {
                        self.surface_work
                            .entry(PRIMARY_WINDOW_ID)
                            .or_default()
                            .waiting = false;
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
                            #[cfg(not(all(
                                not(target_arch = "wasm32"),
                                feature = "frame-capture"
                            )))]
                            frame.schedule_present_with_submission();
                            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
                            if self
                                .capture
                                .as_ref()
                                .is_none_or(|capture| !capture.needs_readback())
                            {
                                frame.schedule_present_with_submission();
                            }
                            Some((texture_handle, frame))
                        } else {
                            if let Err(err) = Surface::present(frame) {
                                eprintln!("failed to present surface frame: {err}");
                            } else {
                                self.surface_work
                                    .entry(PRIMARY_WINDOW_ID)
                                    .or_default()
                                    .presented();
                            }
                            None
                        }
                    }
                    Ok(Poll::Pending) => {
                        self.surface_work
                            .entry(PRIMARY_WINDOW_ID)
                            .or_default()
                            .waiting = true;
                        None
                    }
                    Err(err) => {
                        eprintln!("failed to acquire surface frame: {err}");
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        };

        // A frame that updated but does not render still ends: the systems a
        // rendered frame runs at PostRender run once after its update half.
        #[cfg(not(target_arch = "wasm32"))]
        if acquired_frame.is_some() {
            self.app.run_frame(FrameExecution::RenderOnly);
        } else if execution.updates() {
            self.app.end_unrendered_frame();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(started) = frame_started {
            tracing::trace!(target: "acacia_winit::frame", elapsed_us = started.elapsed().as_micros() as u64,
                updates = execution.updates(), renders = acquired_frame.is_some(), "frame schedule complete");
        }

        #[cfg(target_arch = "wasm32")]
        let finished = if acquired_frame.is_some() {
            self.app.run_frame_guarded(FrameExecution::RenderOnly)
        } else if execution.updates() {
            self.app.end_unrendered_frame_guarded()
        } else {
            Ok(())
        };
        #[cfg(target_arch = "wasm32")]
        let update_failed = if let Err(err) = finished {
            set_web_runtime_error(format!("Acacia runtime update failed: {}", err.message));
            true
        } else {
            false
        };

        // The frame that just ran settled what every window means; the
        // platform hears about it before this frame is presented.
        #[cfg(feature = "accessibility")]
        self.publish_accessibility();

        if let Some((texture_handle, frame)) = acquired_frame {
            if let Some(textures) = self.app.world.get_resource_mut::<TextureStore>() {
                let _ = textures.remove_imported(texture_handle);
            }
            self.app.world.remove_resource::<FrameTarget>();

            // Headless frame capture (native only): copy the freshly rendered
            // swapchain texture back to the CPU before presenting it, then
            // exit once the requested frame has been written.
            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
            if self
                .capture
                .as_ref()
                .is_some_and(|capture| capture.needs_readback())
            {
                frame.schedule_present_with_submission();
            }

            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
            let exit_after_capture = match (
                self.capture.as_mut(),
                self.app.world.get_resource::<GpuDevice>(),
            ) {
                (Some(capture), Some(gpu)) => capture.on_frame(&gpu, &frame.texture),
                _ => false,
            };

            if let Err(err) = Surface::present(frame) {
                eprintln!("failed to present surface frame: {err}");
            } else {
                self.surface_work
                    .entry(PRIMARY_WINDOW_ID)
                    .or_default()
                    .presented();
            }

            #[cfg(all(not(target_arch = "wasm32"), feature = "frame-capture"))]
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
        } else {
            #[cfg(target_arch = "wasm32")]
            if self.has_frame_work() {
                if let Some(window) = self.windows.get(&PRIMARY_WINDOW_ID) {
                    window.request_redraw();
                }
            }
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
                // Only a change into or out of `Hidden` touches visibility, so
                // asking for a shape never reveals a pointer something else
                // hid, and a UI that hid it is the one that brings it back.
                WindowCommand::SetCursorIcon { id, icon } => {
                    let mut reveal = false;
                    self.update_window_state(id, |state| {
                        reveal = state.cursor_icon == WindowCursorIcon::Hidden
                            && icon != WindowCursorIcon::Hidden;
                        state.cursor_icon = icon;
                        if icon == WindowCursorIcon::Hidden {
                            state.cursor_visible = false;
                        } else if reveal {
                            state.cursor_visible = true;
                        }
                    });
                    if let Some(window) = self.windows.get(&id) {
                        if icon == WindowCursorIcon::Hidden {
                            window.set_cursor_visible(false);
                        } else {
                            if reveal {
                                window.set_cursor_visible(true);
                            }
                            window.set_cursor(winit_cursor_icon(icon));
                        }
                    }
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
                // No platform clipboard is wired to the window backend yet.
                // Refuse the exchange explicitly so the window that asked
                // resolves it instead of waiting for an answer forever.
                WindowCommand::ReadClipboardText { id, request }
                | WindowCommand::WriteClipboardText { id, request, .. } => {
                    self.push_window_event(
                        id,
                        WindowEventKind::Clipboard(WindowClipboardResult {
                            request,
                            outcome: WindowClipboardOutcome::Unavailable,
                        }),
                    );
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
        #[cfg(target_os = "ios")]
        if !self.ios_scene_ready() {
            return;
        }
        if !self
            .surface_work
            .get(&id)
            .is_some_and(SurfaceWork::runnable)
        {
            return;
        }
        let waker = self.surface_waker(id);
        let Some(gpu) = self.app.world.get_resource::<GpuDevice>() else {
            return;
        };
        let Some(surface) = self.surfaces.get(&id) else {
            return;
        };

        let frame = match surface.acquire(&waker) {
            Ok(Poll::Ready(frame)) => frame,
            Ok(Poll::Pending) => {
                self.surface_work.entry(id).or_default().waiting = true;
                return;
            }
            Err(err) => {
                eprintln!("failed to acquire surface frame for window {}: {err}", id.0);
                return;
            }
        };
        frame.schedule_present_with_submission();
        let view = frame.texture.create_view(&TextureViewDescriptor::default());
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("acacia_secondary_window_clear"),
        });
        {
            let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("acacia_secondary_window_clear"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(secondary_window_clear_color(id)),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
        }
        if let Err(err) = gpu.submit(encoder.finish()) {
            eprintln!("failed to submit clear for window {}: {err}", id.0);
            return;
        }
        if let Err(err) = Surface::present(frame) {
            eprintln!("failed to present surface frame for window {}: {err}", id.0);
        } else {
            self.surface_work.entry(id).or_default().presented();
        }
    }
}

fn secondary_window_clear_color(id: AcaciaWindowId) -> Color {
    const COLORS: [Color; 4] = [
        Color {
            r: 0.05,
            g: 0.16,
            b: 0.32,
            a: 1.0,
        },
        Color {
            r: 0.18,
            g: 0.09,
            b: 0.26,
            a: 1.0,
        },
        Color {
            r: 0.10,
            g: 0.24,
            b: 0.18,
            a: 1.0,
        },
        Color {
            r: 0.28,
            g: 0.20,
            b: 0.06,
            a: 1.0,
        },
    ];
    let index = id.0.saturating_sub(1) as usize % COLORS.len();
    COLORS[index]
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
