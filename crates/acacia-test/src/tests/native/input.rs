use super::*;
use crate::{TestCommand, TestStatus, acacia_test};

#[acacia_test]
#[derive(Default)]
struct InputCase;
impl ScriptTest for InputCase {
    fn resume(
        &mut self,
        _: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<TestStep, TestFailure> {
        test.input.press("Space");
        test.observe("checkpoint", 1)?;
        test.input.move_pointer(12.0, 24.0);
        test.input.press_mouse("Left");
        test.input.type_text("Acacia");
        test.input.scroll(0.0, -1.0);
        test.input.set_gamepad_button(2, 3, true);
        test.input.set_gamepad_axis(2, 1, -0.25);
        Ok(TestStep::WaitFrames(10))
    }
    fn after_each(
        &mut self,
        _: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        test.input.release("Space");
        test.input.release_mouse("Left");
        test.input.release_all();
        Ok(())
    }
}

#[test]
fn native_input_and_evidence_keep_callback_order_and_teardown_releases() {
    let id = discover()
        .unwrap()
        .into_iter()
        .find(|case| case.name == "InputCase")
        .unwrap()
        .id;
    let (mut world, registry, driver) = execution::setup(&id);
    acacia_script_rs::run_native_update(&mut world, &registry);
    let commands = drain_commands();
    assert_eq!(commands.len(), 8);
    assert!(matches!(&commands[0], TestCommand::Press { key, .. } if key == "Space"));
    assert!(matches!(&commands[1], TestCommand::Observe { name, .. } if name == "checkpoint"));
    assert_eq!(
        commands[6],
        TestCommand::SetGamepadButton {
            device: 2,
            button: 3,
            pressed: true
        }
    );
    assert_eq!(
        commands[7],
        TestCommand::SetGamepadAxis {
            device: 2,
            axis: 1,
            value: -0.25
        }
    );
    let serialized = serde_json::to_vec(&commands).unwrap();
    assert_eq!(
        serde_json::from_slice::<Vec<TestCommand>>(&serialized).unwrap(),
        commands
    );
    cancel();
    world.despawn(driver);
    assert_eq!(snapshot().unwrap().status, TestStatus::Canceled);
    assert_eq!(
        drain_commands(),
        vec![
            TestCommand::Release {
                window: 0,
                key: "Space".into()
            },
            TestCommand::ReleaseMouse {
                window: 0,
                button: "Left".into()
            },
            TestCommand::ReleaseAll
        ]
    );
    assert!(drain_commands().is_empty());
    clear().unwrap();
}
