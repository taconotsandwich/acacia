//! Opt-in native host regression: launch this test executable in a macOS app
//! bundle (or a desktop session elsewhere) with --native-window-qa.
#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use acacia_app::{App, AppExit, FrameDemand, FrameRenderMode, FrameUpdateMode, PlayerSettings, SettingsProvider};
    use acacia_core::WindowId;
    use acacia_ecs::{Phase, Resource, World};
    use acacia_gpu::GpuPlugin;
    use acacia_render::FrameTarget;
    use acacia_window::engine::write_window;
    use acacia_window::{
        PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowDescriptor, WindowInputFrames, WindowPreparation,
        Windows,
    };
    use acacia_winit::{WinitPlugin, run_winit};

    #[derive(Clone, Copy, Default, Debug)]
    struct Counts {
        updates: usize,
        renders: usize,
        shutdowns: usize,
        input_frames: usize,
        secondary_presented: bool,
        /// The primary window's size in its state and of its last frame.
        size: [u32; 2],
        frame_size: [u32; 2],
    }

    enum Action {
        Resize,
        ScriptResize,
        CreateSecondary,
        PrepareSecondary,
        CloseSecondary,
    }

    #[derive(Default)]
    struct State {
        counts: Counts,
        actions: Vec<Action>,
        secondary: Option<WindowId>,
        secondary_ready: bool,
    }

    #[derive(Default)]
    struct Shared {
        state: Mutex<State>,
        changed: Condvar,
    }

    #[derive(Clone, Default)]
    struct Probe(Arc<Shared>);
    impl Resource for Probe {}

    impl Probe {
        fn counts(&self) -> Counts {
            self.0.state.lock().unwrap().counts
        }

        fn wait(&self, condition: impl Fn(Counts) -> bool) -> Result<Counts, String> {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut state = self.0.state.lock().unwrap();
            while !condition(state.counts) {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(format!("host did not make progress: {:?}", state.counts));
                }
                state = self.0.changed.wait_timeout(state, remaining).unwrap().0;
            }
            Ok(state.counts)
        }

        fn settled(&self) -> Result<Counts, String> {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let before = self.counts();
                thread::sleep(Duration::from_millis(150));
                let after = self.counts();
                if before.updates == after.updates && before.renders == after.renders {
                    return Ok(after);
                }
                if Instant::now() >= deadline {
                    return Err(format!("on-demand host failed to become idle: {after:?}"));
                }
            }
        }
    }

    fn update(world: &mut World) {
        assert!(
            world.get_resource::<FrameTarget>().is_none(),
            "updates must not depend on an acquired target"
        );
        let probe = world.resource::<Probe>().clone();
        let mut state = probe.0.state.lock().unwrap();
        if let Some(main) = world.resource::<Windows>().primary() {
            state.counts.size = [main.width, main.height];
        }
        if let Some(id) = state.secondary {
            state.counts.secondary_presented = !world.resource::<WindowPreparation>().contains(id);
            assert!(
                state.secondary_ready || !state.counts.secondary_presented,
                "secondary presented before its content was ready"
            );
        }
        if world.resource::<WindowInputFrames>().iter().any(|(_, frame)| {
            !frame.key_transitions().is_empty()
                || frame.focus_lost()
                || frame
                    .pointers()
                    .any(|pointer| pointer.moved() || !pointer.transitions().is_empty())
        }) {
            state.counts.input_frames += 1;
        }
        for action in std::mem::take(&mut state.actions) {
            match action {
                Action::Resize => world.resource_mut::<WindowCommands>().set_size(720, 400),
                Action::ScriptResize => {
                    let command = WindowCommand::SetSize {
                        id: PRIMARY_WINDOW_ID,
                        width: 800,
                        height: 440,
                    };
                    write_window(world, command).unwrap();
                }
                Action::CreateSecondary => {
                    let descriptor = WindowDescriptor {
                        title: "Acacia lifecycle secondary".into(),
                        size: acacia_window::WindowSize::new(320, 240),
                        click_through: true,
                        ..WindowDescriptor::default()
                    };
                    let id = world.resource_mut::<Windows>().create(&descriptor);
                    world.resource_mut::<WindowCommands>().create_for(id, descriptor);
                    world.resource_mut::<WindowPreparation>().defer(id, |world, _| {
                        world.resource::<Probe>().0.state.lock().unwrap().secondary_ready
                    });
                    state.secondary = Some(id);
                }
                Action::PrepareSecondary => state.secondary_ready = true,
                Action::CloseSecondary => {
                    world
                        .resource_mut::<WindowCommands>()
                        .request_close_for(state.secondary.unwrap());
                }
            }
        }
        state.counts.updates += 1;
        probe.0.changed.notify_all();
    }

    fn render(world: &mut World) {
        assert!(
            world.get_resource::<FrameTarget>().is_some(),
            "render needs an acquired target"
        );
        let target = world.resource::<FrameTarget>();
        let probe = world.resource::<Probe>();
        let mut state = probe.0.state.lock().unwrap();
        state.counts.frame_size = [target.width, target.height];
        state.counts.renders += 1;
        probe.0.changed.notify_all();
    }

    /// One more update and frame, which must find the primary window and its
    /// surface at `size`.
    fn expect_size(probe: &Probe, demand: &FrameDemand, size: [u32; 2]) -> Result<(), String> {
        let before = probe.settled()?;
        demand.request_update();
        demand.request_render();
        probe.wait(|c| c.updates > before.updates && c.renders > before.renders)?;
        let after = probe.settled()?;
        if after.size != size || after.frame_size != size {
            return Err(format!("the window is not {size:?} in physical pixels: {after:?}"));
        }
        Ok(())
    }

    fn exercise(probe: &Probe, demand: &FrameDemand) -> Result<(), String> {
        probe.wait(|c| c.updates > 0 && c.renders > 0)?;
        expect_size(probe, demand, [640, 360])?;
        println!("PASS the window opens at its descriptor's size in physical pixels");
        let initial = probe.settled()?;

        demand.request_render();
        probe.wait(|c| c.renders > initial.renders)?;
        let rendered = probe.settled()?;
        if rendered.updates != initial.updates || rendered.renders != initial.renders + 1 {
            return Err(format!("render-only wake replayed work: {initial:?} -> {rendered:?}"));
        }
        println!("PASS render-only demand survives deferred acquisition without updating");

        demand.request_update();
        probe.wait(|c| c.updates > rendered.updates)?;
        let updated = probe.settled()?;
        if updated.updates != rendered.updates + 1 || updated.renders != rendered.renders {
            return Err(format!(
                "update-only demand rendered or repeated: {rendered:?} -> {updated:?}"
            ));
        }
        println!("PASS update-only demand does not render");

        demand.set_render_mode(FrameRenderMode::Continuous);
        probe.wait(|c| c.renders >= updated.renders + 3)?;
        demand.set_render_mode(FrameRenderMode::OnDemand);
        let continuous_render = probe.settled()?;
        if continuous_render.updates != updated.updates {
            return Err("continuous rendering advanced on-demand simulation".into());
        }
        println!("PASS continuous rendering with on-demand updates");

        demand.set_update_mode(FrameUpdateMode::Continuous);
        probe.wait(|c| c.updates >= continuous_render.updates + 3)?;
        demand.set_update_mode(FrameUpdateMode::OnDemand);
        let continuous_update = probe.settled()?;
        if continuous_update.renders != continuous_render.renders {
            return Err("continuous simulation rendered without demand".into());
        }
        println!("PASS continuous updates with on-demand rendering");

        for (action, size) in [
            (Action::Resize, [720, 400]),
            (Action::ScriptResize, [800, 440]),
            (Action::CreateSecondary, [800, 440]),
        ] {
            let before = probe.counts();
            probe.0.state.lock().unwrap().actions.push(action);
            demand.request_update();
            probe.wait(|c| c.updates > before.updates)?;
            // Commands queued by Update are flushed on the next host iteration.
            demand.request_render();
            probe.wait(|c| c.renders > before.renders)?;
            expect_size(probe, demand, size)?;
        }
        println!("PASS a size request, the host's own or a script's, resizes the window and its surface");

        let before = probe.settled()?;
        for index in 1..=3 {
            demand.request_render();
            probe.wait(|c| c.renders >= before.renders + index)?;
            let after = probe.settled()?;
            if after.secondary_presented {
                return Err("unprepared secondary presented during main redraws".into());
            }
        }
        println!("PASS three main frames while secondary content is unprepared");

        let before = probe.counts();
        probe.0.state.lock().unwrap().actions.push(Action::PrepareSecondary);
        demand.request_update();
        probe.wait(|c| c.renders > before.renders)?;
        probe.settled()?;
        demand.request_update();
        probe.wait(|c| c.secondary_presented)?;
        probe.settled()?;
        println!("PASS retained secondary demand presents before native show without a new render request");

        let before = probe.counts();
        probe.0.state.lock().unwrap().actions.push(Action::CloseSecondary);
        demand.request_update();
        probe.wait(|c| c.updates > before.updates)?;
        probe.settled()?;
        println!("PASS resize and secondary create/close recover to idle");
        Ok(())
    }

    pub fn run() -> Result<(), String> {
        if !std::env::args().any(|arg| arg == "--native-window-qa") {
            println!("native_lifecycle: ignored (requires a desktop session and --native-window-qa)");
            return Ok(());
        }
        let mut app = App::new();
        let config = PlayerSettings {
            default_width: 640,
            default_height: 360,
            target_frame_rate: 60,
            // Native pointer events legitimately request both update and render.
            // Keep the scheduling probe independent of desktop pointer traffic.
            click_through: true,
            frame_update_mode: FrameUpdateMode::OnDemand,
            frame_render_mode: FrameRenderMode::OnDemand,
            ..PlayerSettings::default()
        };
        config.prepare_apply(&app.world).map_err(|error| error.to_string())?(&mut app.world);
        app.add_resource(acacia_gpu::adapter::graphics_config_from_adapter_env().map_err(|error| error.to_string())?);
        app.add_plugin(WinitPlugin);
        app.add_plugin(GpuPlugin);
        let probe = Probe::default();
        app.add_resource(probe.clone());
        app.add_resource(WindowPreparation::default());
        app.add_exclusive_system(Phase::Update, update);
        app.add_exclusive_system(Phase::PreRender, render);
        let shutdown_probe = probe.clone();
        app.add_shutdown_hook("native lifecycle assertions", move |world| {
            let windows = world.resource::<Windows>();
            assert!(windows.get(PRIMARY_WINDOW_ID).is_some());
            let mut state = shutdown_probe.0.state.lock().unwrap();
            if let Some(id) = state.secondary {
                assert!(windows.get(id).is_none(), "secondary must close independently");
            }
            state.counts.shutdowns += 1;
            Ok(())
        });
        let demand = app.world.resource::<FrameDemand>().clone();
        let exit = AppExit::default();
        app.add_resource(exit.clone());
        let driver_probe = probe.clone();
        let driver = thread::spawn(move || {
            let result = exercise(&driver_probe, &demand);
            if let Err(error) = &result {
                eprintln!("FAIL {error}; observed {:?}", driver_probe.counts());
            }
            let before_exit = driver_probe.counts();
            exit.request_with_code(if result.is_ok() { 0 } else { 1 });
            demand.request_render();
            (result, before_exit)
        });
        run_winit(app).map_err(|error| error.to_string())?;
        let (result, before_exit) = driver.join().map_err(|_| "driver panicked")?;
        result?;
        let after_exit = probe.counts();
        if after_exit.updates != before_exit.updates || after_exit.shutdowns != 1 {
            return Err(format!(
                "render-only exit violated lifecycle: {before_exit:?} -> {after_exit:?}"
            ));
        }
        println!("PASS render-only exit and exactly one shutdown");
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    native::run()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    println!("native_lifecycle: ignored (requires a native desktop host)");
}
