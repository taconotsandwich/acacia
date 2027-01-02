use super::*;
use acacia_script_rs::script::ScriptCtx;
use acacia_test::{
    TestFailure, TestStatus, acacia_test,
    native::{Expect, ScriptTest, TestContext, TestStep},
};

#[acacia_test(max_frames = 180)]
#[derive(Default)]
struct CreateProject {
    step: usize,
    package: String,
}

impl ScriptTest for CreateProject {
    fn resume(&mut self, cx: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        let state = cx.resource::<LauncherState>().unwrap();
        let window = test.ui_window(acacia_core::WindowId::PRIMARY);
        match self.step {
            0 => window.element("new-project").click(),
            1 => window.element("project-name").click(),
            2 => window.element("project-name").type_text("Invalid Name"),
            3 => window.element("create-project").expect_enabled(false),
            4 => {
                Expect::is_true(state.create_error.is_empty())?;
                window.element("project-name").expect_text("Invalid Name");
                self.package = state
                    .controller
                    .wizard()
                    .rows()
                    .into_iter()
                    .find(|row| !row.is_header && row.editable && !row.requested && !row.action.is_empty())
                    .ok_or_else(|| TestFailure::assertion("no optional package available"))?
                    .id;
                window.element("package-filter").click();
            }
            5 => window.element("package-filter").type_text(&self.package),
            6 => window
                .element("packages")
                .item(self.package.clone(), "package-toggle")
                .click(),
            7 => {
                Expect::is_true(
                    state
                        .controller
                        .wizard()
                        .rows()
                        .iter()
                        .find(|row| row.id == self.package)
                        .unwrap()
                        .requested,
                )?;
                window.element("project-name").click();
            }
            8 => {
                let field = window.element("project-name");
                let modifier = if cfg!(target_os = "macos") {
                    "MetaLeft"
                } else {
                    "ControlLeft"
                };
                for (key, down) in [(modifier, true), ("KeyA", true), ("KeyA", false), (modifier, false)] {
                    field.key(key, down);
                }
            }
            9 => window.element("project-name").type_text("workflow-project"),
            10 => window.element("create-project").click(),
            11 => {
                Expect::is_true(state.create_error.is_empty())?;
                Expect::is_false(state.controller.wizard().open)?;
                let project = state.controller.selection().unwrap();
                Expect::equal("workflow-project", project.name.as_str())?;
                let manifest = std::fs::read_to_string(project.path.join("workflow-project.acaprj"))
                    .map_err(|error| TestFailure::assertion(error.to_string()))?;
                Expect::is_true(manifest.contains(&self.package))?;
                window
                    .element("projects")
                    .item(project.path.to_string_lossy().into_owned(), "project-card")
                    .click();
            }
            12 => {
                // No editor sits beside the test launcher, so the open fails
                // before the editor starts, and says so in place of the
                // inspector.
                window
                    .element("opening-heading")
                    .expect_text("Couldn't start the editor");
                window.element("dismiss-opening").click();
            }
            13 => window.element("more-actions").click(),
            14 => window.element("trash-project").click(),
            15 => {
                drop(state);
                // The native dialog answers Cancel.
                let mut state = cx.resource_mut::<LauncherState>().unwrap();
                let request = state
                    .delete_request
                    .take()
                    .ok_or_else(|| TestFailure::assertion("Trash asked no dialog".to_string()))?;
                state.delete_result(request, None);
            }
            16 => {
                Expect::equal("Delete canceled", state.status.as_str())?;
                Expect::equal(1, state.controller.projects().len())?;
                Expect::is_true(
                    state.controller.projects()[0]
                        .path
                        .join("workflow-project.acaprj")
                        .is_file(),
                )?;
                test.observe("created-package", &self.package)?;
                return Ok(TestStep::Complete);
            }
            _ => unreachable!(),
        }
        self.step += 1;
        Ok(TestStep::WaitFrames(4))
    }
}

#[test]
fn framework_creates_a_project_from_typed_input_and_filtered_packages() {
    let mut fixture = Fixture::new();
    let descriptor = acacia_test::native::discover()
        .unwrap()
        .into_iter()
        .find(|test| test.name == "CreateProject")
        .unwrap();
    let evidence = acacia_test_host::evidence::Evidence::new(
        fixture.directory.path().join("artifacts"),
        fixture.directory.path(),
        &descriptor.id,
        false,
    )
    .unwrap();
    let result = pollster::block_on(acacia_test_host::runtime_host::run_native(
        std::mem::replace(&mut fixture.app, App::new()),
        &descriptor.id,
        Default::default(),
        evidence,
    ))
    .unwrap();
    assert_eq!(result.status, TestStatus::Passed, "{:#?}", result.failures);
    let projects = fixture.directory.path().join("projects");
    assert!(projects.join("workflow-project/workflow-project.acaprj").is_file());
    assert!(!projects.join("Invalid Name").exists());
}
