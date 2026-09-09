use super::context::CommandQueue;
use crate::{SourceLocation, TestCommand, UiTestAction};

pub struct TestUiElement {
    canvas: String,
    element: String,
    commands: CommandQueue,
}

impl TestUiElement {
    pub(super) fn new(canvas: String, element: String, commands: CommandQueue) -> Self {
        Self {
            canvas,
            element,
            commands,
        }
    }

    #[track_caller]
    pub fn click(&self) {
        self.enqueue(UiTestAction::Click);
    }
    #[track_caller]
    pub fn expect_text(&self, value: impl Into<String>) {
        self.enqueue(UiTestAction::ExpectText {
            value: value.into(),
        });
    }
    #[track_caller]
    pub fn expect_visible(&self, value: bool) {
        self.enqueue(UiTestAction::ExpectVisible { value });
    }
    #[track_caller]
    pub fn expect_enabled(&self, value: bool) {
        self.enqueue(UiTestAction::ExpectEnabled { value });
    }
    #[track_caller]
    pub fn expect_checked(&self, value: bool) {
        self.enqueue(UiTestAction::ExpectChecked { value });
    }
    #[track_caller]
    fn enqueue(&self, action: UiTestAction) {
        let caller = std::panic::Location::caller();
        self.commands.push(TestCommand::Ui {
            canvas: self.canvas.clone(),
            element: self.element.clone(),
            action,
            source: Some(SourceLocation {
                file: caller.file().into(),
                line: caller.line(),
            }),
        });
    }
}

#[cfg(test)]
mod tests {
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
}
