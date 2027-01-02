use super::*;
use crate::native::TestContext;

#[test]
fn window_locators_and_raw_input_preserve_window_and_item_identity() {
    let mut context = TestContext::default();
    let panel = context.ui_window("Inspector");
    panel.focus(true);
    panel.element("properties").item("position", "field").pointer_down();
    panel.element("properties").item(4_i64, "field").pointer_up();
    panel.resize(900, 600);
    panel.close();
    panel.expect_open(false);
    context
        .ui_window(acacia_core::engine::window_id_from_raw(9))
        .focus(false);
    context.input.set_window(acacia_core::engine::window_id_from_raw(7));
    context.input.press("Space");
    let commands = context.drain_commands();
    for command in &commands {
        assert_eq!(
            serde_json::from_value::<TestCommand>(serde_json::to_value(command).unwrap()).unwrap(),
            *command
        );
    }
    let wire = serde_json::to_value(&commands[1]).unwrap();
    assert_eq!(
        wire["target"],
        serde_json::json!({"scope":"window","window":"Inspector","element":"properties","item":{"key":"position","element":"field"}})
    );
    let mut by_id = commands.iter().filter_map(|command| match command {
        TestCommand::Window { window, .. } => Some(serde_json::to_value(window).unwrap()),
        _ => None,
    });
    assert_eq!(by_id.next_back(), Some(serde_json::json!(9)));
    assert_eq!(
        commands.last(),
        Some(&TestCommand::Press {
            window: 7,
            key: "Space".into()
        })
    );
}

#[test]
fn retained_locator_queues_in_order_and_keeps_the_authored_call_site() {
    let mut context = TestContext::default();
    let locator = context.ui_element("Hud", "choice");
    locator.expect_checked(false);
    let line = line!() + 1;
    locator.click();
    locator.expect_checked(true);
    let commands = context.drain_commands();
    assert_eq!(commands.len(), 3);
    let TestCommand::UI { target, action, source } = &commands[1] else {
        panic!("expected UI command");
    };
    assert_eq!(target, &UITestTarget::fixture("Hud", "choice"));
    assert_eq!(*action, UITestAction::Click);
    assert_eq!(source.as_ref().unwrap().line, line);
    assert_eq!(source.as_ref().unwrap().file, file!());
    let wire = serde_json::to_value(&commands[0]).unwrap();
    assert_eq!(
        wire["action"],
        serde_json::json!({"kind":"expect_checked","value":false})
    );
    assert_eq!(serde_json::from_value::<TestCommand>(wire).unwrap(), commands[0]);
    locator.expect_visible(true);
    assert_eq!(context.drain_commands().len(), 1);
    assert!(context.drain_commands().is_empty());
    let mut independent = TestContext::default();
    assert!(independent.drain_commands().is_empty());
}
