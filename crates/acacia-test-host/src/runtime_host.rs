#[cfg(any(feature = "player", feature = "web"))]
pub(crate) mod fixtures;
use acacia_app::{App, ControlledClock, Time};
use acacia_ecs::FixedTimestep;
use acacia_test::{TestCommand, TestFailure, TestPresentation, UiTestAction};

use crate::Host;
use acacia_script_rs::NodeRef;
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
    pub fn new(
        app: App,
        clock: ControlledClock,
        presentation: TestPresentation,
    ) -> Result<Self, TestFailure> {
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

    fn prepare(
        app: &mut App,
        clock: ControlledClock,
        presentation: TestPresentation,
    ) -> Result<(), TestFailure> {
        if presentation == TestPresentation::Windowed {
            return Err(capability(
                "controlled application tests require headless or offscreen presentation",
            ));
        }
        acacia_runtime::apply_controlled_clock(app, clock)
            .map_err(|error| TestFailure::new(acacia_test::FailureKind::Setup, error))?;
        if presentation == TestPresentation::Offscreen {
            #[cfg(feature = "rendering")]
            {
                let (width, height) = app
                    .world
                    .get_resource::<acacia_app::PlayerConfig>()
                    .map(|config| (config.default_width, config.default_height))
                    .unwrap_or((1280, 720));
                crate::rendering::install(&mut app.world, width, height)?;
            }
            #[cfg(not(feature = "rendering"))]
            return Err(capability("application has no offscreen rendering package"));
        }
        #[cfg(feature = "input")]
        if let Some(input) = app.world.get_resource_mut::<acacia_input::InputResource>() {
            let queue = acacia_input::injection::InputQueue::install(input);
            app.world.insert_resource(queue);
        }
        Ok(())
    }
}

impl Host for ApplicationHost {
    fn step(&mut self) -> Result<(), String> {
        let app = self.app.as_mut().ok_or("application test is not active")?;
        self.clock
            .ok_or("application test clock is not installed")?
            .advance(app);
        let frame = app.world.resource::<Time>().frame_count();
        crate::evidence::prepare_frame(&mut app.world, frame);
        #[cfg(feature = "input")]
        {
            let queue = app
                .world
                .get_resource::<acacia_input::injection::InputQueue>()
                .map(|queue| queue.clone());
            if let Some(queue) = queue {
                let input = app.world.resource::<acacia_input::InputResource>();
                queue.queue(&self.pending, input.raw_state.mouse.position);
            }
            #[cfg(feature = "window")]
            if let Some(frames) = app
                .world
                .get_resource_mut::<acacia_window::WindowInputFrames>()
            {
                acacia_window::injection::report_frame(frames, self.pending.events());
            }
            self.pending.finish_frame();
        }
        let outcome = app.update_guarded().map_err(|panic| panic.message);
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

    fn shutdown(&mut self) -> Result<(), String> {
        let Some(mut app) = self.app.take() else {
            return Ok(());
        };
        let result = app.shutdown().map_err(|error| error.to_string());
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

    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, String> {
        #[cfg(feature = "managed")]
        {
            let app = self.app.as_mut().ok_or("application test is not active")?;
            acacia_runtime::dispatch_managed_test(&mut app.world, &request.to_string())
        }
        #[cfg(not(feature = "managed"))]
        {
            let _ = request;
            Err("application has no managed script runtime".into())
        }
    }

    fn queue_input(&mut self, command: &TestCommand) -> Result<(), String> {
        #[cfg(feature = "input")]
        {
            let app = self.app.as_ref().ok_or("application test is not active")?;
            crate::input::queue(&app.world, &mut self.pending, command)
        }
        #[cfg(not(feature = "input"))]
        {
            let _ = command;
            Err("application has no input package".into())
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
                crate::rendering::capture(&app.world, app.world.resource::<Time>().frame_count())
                    .await
            }
            #[cfg(not(feature = "rendering"))]
            Err(capability("application has no rendering package"))
        })
    }

    fn execute_ui(
        &mut self,
        aliases: &BTreeMap<String, NodeRef>,
        canvas: &str,
        element: &str,
        action: UiTestAction,
    ) -> Result<(), TestFailure> {
        #[cfg(feature = "ui")]
        {
            let app = self
                .app
                .as_ref()
                .ok_or_else(|| capability("application test is not active"))?;
            let commands = crate::ui::resolve(&app.world, aliases, canvas, element, action)?;
            for command in commands {
                self.queue_input(&command).map_err(capability)?;
            }
            Ok(())
        }
        #[cfg(not(feature = "ui"))]
        {
            let _ = (aliases, canvas, element, action);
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

#[cfg(any(feature = "player", feature = "web"))]
pub(crate) async fn shutdown(
    host: &mut dyn Host,
    session: Option<crate::TestSession>,
) -> Result<(), TestFailure> {
    use acacia_test::FailureKind;
    let mut failures = if let Some(session) = session {
        session
            .finish(host, true)
            .await
            .failures
            .into_iter()
            .filter(|failure| failure.kind != FailureKind::Canceled)
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    if let Err(error) = host.shutdown() {
        failures.push(TestFailure::new(FailureKind::Teardown, error));
    }
    #[cfg(feature = "native")]
    {
        failures.extend(acacia_test::native::drain_gameplay_faults());
        if let Err(failure) = acacia_test::native::clear() {
            failures.push(failure);
        }
        acacia_test::native::clear_gameplay_fault_observer();
    }
    if failures.is_empty() {
        return Ok(());
    }
    // The shutdown wire has one failure slot. Preserve each original kind and
    // diagnostic in its message while classifying the failed cleanup as teardown.
    let message = failures
        .iter()
        .map(|failure| format!("{:?}: {}", failure.kind, failure.message))
        .collect::<Vec<_>>()
        .join("; ");
    let mut failure = failures[0].clone();
    failure.actual = Some(serde_json::json!({ "failures": failures }));
    failure.kind = FailureKind::Teardown;
    failure.message = message;
    Err(failure)
}
