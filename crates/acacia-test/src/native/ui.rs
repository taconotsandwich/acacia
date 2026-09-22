use super::context::CommandQueue;
use crate::{
    SourceLocation, TestCommand, TestWindow, UiTestAction, UiTestItem, UiTestKey, UiTestTarget,
    WindowTestAction,
};

pub struct TestUiElement {
    target: UiTestTarget,
    commands: CommandQueue,
}

impl TestUiElement {
    pub(super) fn new(target: UiTestTarget, commands: CommandQueue) -> Self {
        Self { target, commands }
    }

    pub fn item(mut self, key: impl Into<UiTestKey>, element: impl Into<String>) -> Self {
        self.target.item = Some(UiTestItem {
            key: key.into(),
            element: element.into(),
        });
        self
    }

    #[track_caller]
    pub fn pointer_down(&self) {
        self.enqueue(UiTestAction::PointerDown);
    }
    #[track_caller]
    pub fn pointer_up(&self) {
        self.enqueue(UiTestAction::PointerUp);
    }
    #[track_caller]
    pub fn move_pointer(&self) {
        self.enqueue(UiTestAction::MovePointer);
    }
    #[track_caller]
    pub fn type_text(&self, text: impl Into<String>) {
        self.enqueue(UiTestAction::TypeText { text: text.into() });
    }
    #[track_caller]
    pub fn key(&self, key: impl Into<String>, pressed: bool) {
        self.enqueue(UiTestAction::Key {
            key: key.into(),
            pressed,
        });
    }
    #[track_caller]
    pub fn scroll(&self, x: f32, y: f32) {
        self.enqueue(UiTestAction::Scroll { x, y });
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
            target: self.target.clone(),
            action,
            source: Some(SourceLocation {
                file: caller.file().into(),
                line: caller.line(),
            }),
        });
    }
}

pub struct TestUiWindow {
    window: TestWindow,
    commands: CommandQueue,
}

impl TestUiWindow {
    pub(super) fn new(window: TestWindow, commands: CommandQueue) -> Self {
        Self { window, commands }
    }
    pub fn element(&self, element: impl Into<String>) -> TestUiElement {
        TestUiElement::new(
            UiTestTarget::window(self.window.clone(), element),
            self.commands.clone(),
        )
    }
    #[track_caller]
    pub fn focus(&self, focused: bool) {
        self.enqueue(WindowTestAction::Focus { focused });
    }
    #[track_caller]
    pub fn resize(&self, width: u32, height: u32) {
        self.enqueue(WindowTestAction::Resize { width, height });
    }
    #[track_caller]
    pub fn close(&self) {
        self.enqueue(WindowTestAction::Close);
    }
    #[track_caller]
    pub fn expect_open(&self, value: bool) {
        self.enqueue(WindowTestAction::ExpectOpen { value });
    }
    #[track_caller]
    fn enqueue(&self, action: WindowTestAction) {
        let caller = std::panic::Location::caller();
        self.commands.push(TestCommand::Window {
            window: self.window.clone(),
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
