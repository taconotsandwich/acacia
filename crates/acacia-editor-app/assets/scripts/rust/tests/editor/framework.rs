use super::*;
use acacia_script_rs::ScriptCtx;
use acacia_test::{
    acacia_test,
    native::{Expect, ScriptTest, TestContext, TestStep},
    TestFailure, TestStatus,
};

#[acacia_test(max_frames = 180)]
#[derive(Default)]
struct InspectorHistory {
    step: usize,
    original: String,
    edited: String,
    count: usize,
}

impl ScriptTest for InspectorHistory {
    fn resume(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<TestStep, TestFailure> {
        let snapshot = cx.resource::<SessionHandle>().unwrap().read().snapshot;
        let window = test.ui_window(0);
        match self.step {
            0 => {
                self.count = snapshot.nodes.len();
                window.element("menu-edit-open").click();
            }
            1 => window
                .element("menu-edit")
                .item("duplicate", "menu-command")
                .click(),
            2 => {
                Expect::equal(self.count + 1, snapshot.nodes.len())?;
                self.original = snapshot.selected_node_position.clone();
                window
                    .element("hierarchy")
                    .item(snapshot.selected_node_id.clone(), "hierarchy-row")
                    .click();
            }
            3 => position(&snapshot, test)?.click(),
            4 => {
                let field = position(&snapshot, test)?;
                let modifier = if cfg!(target_os = "macos") {
                    "MetaLeft"
                } else {
                    "ControlLeft"
                };
                for (key, down) in [
                    (modifier, true),
                    ("KeyA", true),
                    ("KeyA", false),
                    (modifier, false),
                ] {
                    field.key(key, down);
                }
            }
            5 => position(&snapshot, test)?.type_text("12.5"),
            6 => {
                let field = position(&snapshot, test)?;
                field.expect_text("12.5");
                field.key("Enter", true);
                field.key("Enter", false);
            }
            7 => {
                self.edited = snapshot.selected_node_position.clone();
                Expect::not_equal(&self.original, &self.edited)?;
                Expect::is_true(self.edited.contains("12.5"))?;
                // The focused field owns Undo until focus leaves it. A row
                // takes no focus, as in Slint; the editor's own scope takes a
                // press on the status bar.
                window.element("status").click();
            }
            8 => window.element("menu-edit-open").click(),
            9 => window
                .element("menu-edit")
                .item("undo", "menu-command")
                .click(),
            10 => {
                Expect::equal(&self.original, &snapshot.selected_node_position)?;
                window.element("menu-edit-open").click();
            }
            11 => {
                let redo = window.element("menu-edit").item("redo", "menu-command");
                redo.expect_enabled(true);
                redo.click();
            }
            12 => {
                Expect::equal(&self.edited, &snapshot.selected_node_position)?;
                window.element("hierarchy-filter").click();
            }
            13 => window
                .element("hierarchy-filter")
                .type_text("no-node-matches-this"),
            14 => {
                window
                    .element("hierarchy-filter")
                    .expect_text("no-node-matches-this");
                Expect::equal(self.count + 1, snapshot.nodes.len())?;
                test.observe("edited-position", &self.edited)?;
                return Ok(TestStep::Complete);
            }
            _ => unreachable!(),
        }
        self.step += 1;
        Ok(TestStep::WaitFrames(4))
    }
}

fn position(
    snapshot: &acacia_editor::state::EditorPanelSnapshot,
    test: &TestContext,
) -> Result<acacia_test::native::TestUiElement, TestFailure> {
    use acacia_editor::presentation::{
        asset_structure::AssetStructurePanel, inspector::InspectorPanel,
    };
    let panel =
        InspectorPanel::from_snapshot(snapshot, &AssetStructurePanel::from_snapshot(snapshot));
    let row = panel
        .rows
        .into_iter()
        .find(|row| row.field_key == "position")
        .ok_or_else(|| TestFailure::assertion("selected node has no position field"))?;
    Ok(test
        .ui_window(0)
        .element("inspector-fields")
        .item(row.key, "field-channel-0"))
}

#[test]
fn framework_drives_editor_inspector_history_and_keyed_hierarchy() {
    let (mut app, thread, _) = fixture();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    let directory = tempfile::tempdir().unwrap();
    let descriptor = acacia_test::native::discover()
        .unwrap()
        .into_iter()
        .find(|test| test.name == "InspectorHistory")
        .unwrap();
    let evidence = acacia_test_host::evidence::Evidence::new(
        directory.path().join("artifacts"),
        directory.path(),
        &descriptor.id,
        false,
    )
    .unwrap();
    let result = pollster::block_on(acacia_test_host::runtime_host::run_native(
        app,
        &descriptor.id,
        Default::default(),
        evidence,
    ));
    thread.stop().unwrap();
    let result = result.unwrap();
    assert_eq!(result.status, TestStatus::Passed, "{:#?}", result.failures);
}
