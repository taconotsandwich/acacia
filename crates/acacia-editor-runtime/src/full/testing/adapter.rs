use std::collections::BTreeMap;

use acacia_editor_play::PlayModeBackend;
use acacia_script_rs::NodeRef;
use acacia_test::{TestCommand, TestFailure, UiTestAction};

use super::RuntimePlayBackend;

impl acacia_test_host::Host for RuntimePlayBackend {
    fn step(&mut self) -> Result<(), String> {
        PlayModeBackend::step(self, 1)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn clock(&self) -> (u64, u64) {
        let world = self
            .session
            .as_ref()
            .map(|session| &session.app.world)
            .or_else(|| {
                self.cleanup_pending
                    .as_ref()
                    .map(|session| &session.app.world)
            });
        world
            .map(|world| {
                (
                    world
                        .get_resource::<acacia_app::Time>()
                        .map_or(0, |time| time.frame_count()),
                    world
                        .get_resource::<acacia_ecs::FixedTimestep>()
                        .map_or(0, |fixed| fixed.tick_count),
                )
            })
            .unwrap_or_default()
    }

    fn shutdown(&mut self) -> Result<(), String> {
        PlayModeBackend::exit(self).map_err(|error| error.to_string())
    }

    fn is_active(&self) -> bool {
        PlayModeBackend::is_active(self)
    }

    fn capture_logs(&mut self) {
        if let Some(session) = self.session.as_mut() {
            super::capture_logs(&mut session.app.world);
        }
        if let Some(session) = self.cleanup_pending.as_mut() {
            super::capture_logs(&mut session.app.world);
        }
    }

    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, String> {
        self.ensure_drivable().map_err(|error| error.to_string())?;
        let session = self.session.as_mut().ok_or("test host is not active")?;
        acacia_runtime::dispatch_managed_test(&mut session.app.world, &request.to_string())
    }

    fn queue_input(&mut self, command: &TestCommand) -> Result<(), TestFailure> {
        self.require_gameplay_host()?;
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| TestFailure::assertion("test host is not active"))?;
        super::super::input::queue_test_input(session, command)
            .map_err(|error| TestFailure::assertion(error.to_string()))
    }

    fn capture_frame(&mut self) -> acacia_test_host::CaptureFuture<'_> {
        Box::pin(async move {
            if self.test_host == Some(acacia_test::TestHost::Editor) {
                #[cfg(feature = "editor-package-acacia-rendering3d")]
                if let Some(viewport) = self
                    .test_editor_viewport
                    .as_ref()
                    .and_then(std::rc::Weak::upgrade)
                {
                    return viewport
                        .try_borrow_mut()
                        .map_err(|error| {
                            TestFailure::new(
                                acacia_test::FailureKind::Infrastructure,
                                error.to_string(),
                            )
                        })?
                        .capture();
                }
                return Err(TestFailure::new(
                    acacia_test::FailureKind::Capability,
                    "the Editor authoring session has no active offscreen viewport",
                ));
            }
            super::rendering::capture(self).await
        })
    }

    fn execute_ui(
        &mut self,
        aliases: &BTreeMap<String, NodeRef>,
        canvas: &str,
        element: &str,
        action: UiTestAction,
    ) -> Result<(), TestFailure> {
        self.require_gameplay_host()?;
        #[cfg(feature = "editor-package-acacia-ui")]
        {
            let session = self
                .session
                .as_ref()
                .ok_or_else(|| TestFailure::assertion("test host is not active"))?;
            let commands = acacia_test_host::ui::resolve(
                &session.app.world,
                aliases,
                canvas,
                element,
                action,
            )?;
            for command in commands {
                self.queue_input(&command)?;
            }
            Ok(())
        }
        #[cfg(not(feature = "editor-package-acacia-ui"))]
        {
            let _ = (aliases, canvas, element, action);
            Err(TestFailure::new(
                acacia_test::FailureKind::Capability,
                "this test host has no UI package",
            ))
        }
    }
}

impl RuntimePlayBackend {
    fn require_gameplay_host(&self) -> Result<(), TestFailure> {
        if self.test_host == Some(acacia_test::TestHost::Editor) {
            return Err(TestFailure::new(acacia_test::FailureKind::Capability,
                "gameplay input and semantic UI actions cannot target an Editor authoring session; use the typed Editor APIs"));
        }
        Ok(())
    }
}
