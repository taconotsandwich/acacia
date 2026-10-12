use super::*;
use crate::native::TestContext;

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
    let TestCommand::Ui {
        canvas,
        element,
        action,
        source,
    } = &commands[1]
    else {
        panic!("expected UI command");
    };
    assert_eq!(canvas, "Hud");
    assert_eq!(element, "choice");
    assert_eq!(*action, UiTestAction::Click);
    assert_eq!(source.as_ref().unwrap().line, line);
    assert_eq!(source.as_ref().unwrap().file, file!());
    let wire = serde_json::to_value(&commands[0]).unwrap();
    assert_eq!(
        wire["action"],
        serde_json::json!({"kind":"expect_checked","value":false})
    );
    assert_eq!(
        serde_json::from_value::<TestCommand>(wire).unwrap(),
        commands[0]
    );
    locator.expect_visible(true);
    assert_eq!(context.drain_commands().len(), 1);
    assert!(context.drain_commands().is_empty());
    let mut independent = TestContext::default();
    assert!(independent.drain_commands().is_empty());
}
