#[cfg(any(feature = "player", feature = "web"))]
pub(crate) mod fixtures;
#[cfg(feature = "native")]
mod native;
use acacia_app::{App, ControlledClock, Time};
use acacia_ecs::FixedTimestep;
use acacia_test::{TestCommand, TestFailure, TestPresentation, UITestAction};
#[cfg(feature = "player")]
pub(crate) use native::append_driver;
#[cfg(feature = "native")]
pub use native::run_native;

use crate::{Host, HostError};
use acacia_script_host::reference::NodeId;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct ApplicationHost {
    app: Option<App>,
    clock: Option<acacia_app::ControlledClock>,
    presentation: Option<TestPresentation>,
    #[cfg(feature = "input")]
    pending: acacia_input::injection::PendingInput,
}

fn capability(message: impl Into<String>) -> TestFailure {
    TestFailure::new(acacia_test::FailureKind::Capability, message)
}

impl ApplicationHost {
    pub fn world(&self) -> Option<&acacia_ecs::World> {
        self.app.as_ref().map(|app| &app.world)
    }

    pub fn new(app: App, clock: ControlledClock, presentation: TestPresentation) -> Result<Self, TestFailure> {
        let mut host = Self {
            app: Some(app),
            clock: Some(clock),
            presentation: Some(presentation),
            #[cfg(feature = "input")]
            pending: Default::default(),
        };
        let app = host.app.as_mut().expect("application was just installed");
        if let Err(failure) = Self::prepare(app, clock, presentation) {
            if let Err(cleanup) = host.shutdown() {
                return Err(TestFailure::new(
                    acacia_test::FailureKind::Teardown,
                    format!("{failure}; shutdown: {cleanup}"),
                ));
            }
            return Err(failure);
        }
        Ok(host)
    }

    fn prepare(app: &mut App, clock: ControlledClock, presentation: TestPresentation) -> Result<(), TestFailure> {
        if presentation == TestPresentation::Windowed {
            return Err(capability(
                "controlled application tests require headless or offscreen presentation",
            ));
        }
        acacia_runtime::apply_controlled_clock(app, clock)
            .map_err(|error| TestFailure::new(acacia_test::FailureKind::Setup, error.to_string()))?;
        if presentation == TestPresentation::Offscreen {
            #[cfg(feature = "rendering")]
            {
                let (width, height) = app
                    .world
                    .get_resource::<acacia_app::PlayerSettings>()
                    .map(|config| (config.default_width, config.default_height))
                    .unwrap_or((1280, 720));
                crate::rendering::install(&mut app.world, width, height)?;
            }
            #[cfg(not(feature = "rendering"))]
            return Err(capability("application has no offscreen rendering package"));
        }
        #[cfg(feature = "input")]
        if let Some(mut input) = app.world.get_resource_mut::<acacia_input::Input>() {
            let queue =
                acacia_input::injection::InputQueue::install(acacia_input::engine::InputState::of_mut(&mut input));
            app.world.insert_resource(queue);
        }
        #[cfg(feature = "window")]
        crate::windows::apply_commands(&mut app.world);
        Ok(())
    }
}

impl Host for ApplicationHost {
    fn step(&mut self) -> Result<(), HostError> {
        let app = self.app.as_mut().ok_or(HostError::NotActive)?;
        self.clock.ok_or(HostError::ClockNotInstalled)?.advance(app);
        let frame = app.world.resource::<Time>().frame_count();
        crate::evidence::prepare_frame(&mut app.world, frame);
        #[cfg(feature = "input")]
        {
            let queue = app
                .world
                .get_resource::<acacia_input::injection::InputQueue>()
                .map(|queue| queue.clone());
            if let Some(queue) = queue {
                let input = app.world.resource::<acacia_input::Input>();
                let state = acacia_input::engine::InputState::of(&input);
                queue.queue(
                    &self.pending,
                    state.raw_state.mouse.position,
                    state.text_input_claimed(),
                );
            }
            #[cfg(feature = "window")]
            crate::input::report_frame(&mut app.world, &self.pending);
            self.pending.finish_frame();
        }
        let outcome = app.update_guarded().map_err(HostError::from);
        #[cfg(feature = "window")]
        crate::windows::apply_commands(&mut app.world);
        crate::evidence::capture_logs(&mut app.world);
        outcome
    }

    fn clock(&self) -> (u64, u64) {
        self.app
            .as_ref()
            .map(|app| {
                (
                    app.world.resource::<Time>().frame_count(),
                    app.world.resource::<FixedTimestep>().tick_count,
                )
            })
            .unwrap_or_default()
    }

    fn shutdown(&mut self) -> Result<(), HostError> {
        let Some(mut app) = self.app.take() else {
            return Ok(());
        };
        let result = app.shutdown().map_err(HostError::from);
        crate::evidence::capture_logs(&mut app.world);
        result
    }

    fn is_active(&self) -> bool {
        self.app.is_some()
    }

    fn capture_logs(&mut self) {
        if let Some(app) = self.app.as_mut() {
            crate::evidence::capture_logs(&mut app.world);
        }
    }

    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, HostError> {
        #[cfg(feature = "managed")]
        {
            let app = self.app.as_mut().ok_or(HostError::NotActive)?;
            acacia_runtime::dispatch_managed_test(&mut app.world, &request.to_string())
                .map_err(HostError::managed_dispatch)
        }
        #[cfg(not(feature = "managed"))]
        {
            let _ = request;
            Err(HostError::NoManagedRuntime)
        }
    }

    fn queue_input(&mut self, command: &TestCommand) -> Result<(), TestFailure> {
        #[cfg(feature = "input")]
        {
            let app = self
                .app
                .as_mut()
                .ok_or_else(|| TestFailure::assertion("application test is not active"))?;
            crate::input::queue(&mut app.world, &mut self.pending, command)
                .map_err(|error| TestFailure::assertion(error.to_string()))
        }
        #[cfg(not(feature = "input"))]
        {
            let _ = command;
            Err(capability("application has no input package"))
        }
    }

    fn capture_frame(&mut self) -> crate::CaptureFuture<'_> {
        Box::pin(async move {
            if self.presentation != Some(TestPresentation::Offscreen) {
                return Err(capability("frame capture requires offscreen presentation"));
            }
            #[cfg(feature = "rendering")]
            {
                let app = self
                    .app
                    .as_ref()
                    .ok_or_else(|| capability("application test is not active"))?;
                crate::rendering::capture(&app.world, app.world.resource::<Time>().frame_count()).await
            }
            #[cfg(not(feature = "rendering"))]
            Err(capability("application has no rendering package"))
        })
    }

    fn execute_ui(
        &mut self,
        aliases: &BTreeMap<String, NodeId>,
        target: &acacia_test::UITestTarget,
        action: UITestAction,
    ) -> Result<(), TestFailure> {
        #[cfg(feature = "ui")]
        {
            let app = self
                .app
                .as_ref()
                .ok_or_else(|| capability("application test is not active"))?;
            let commands = crate::ui::resolve(&app.world, aliases, target, action)?;
            for command in commands {
                self.queue_input(&command)?;
            }
            Ok(())
        }
        #[cfg(not(feature = "ui"))]
        {
            let _ = (aliases, target, action);
            Err(capability("application has no UI package"))
        }
    }
}

impl Drop for ApplicationHost {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

#[cfg(test)]
#[path = "tests/runtime_host.rs"]
mod tests;
