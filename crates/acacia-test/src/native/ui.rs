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
#[path = "../tests/native/ui/mod.rs"]
mod tests;
