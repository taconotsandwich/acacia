use super::context::CommandQueue;
use crate::{
    SourceLocation, TestCommand, TestWindow, UITestAction, UITestItem, UITestKey, UITestTarget, WindowTestAction,
};

pub struct TestUIElement {
    target: UITestTarget,
    commands: CommandQueue,
}

impl TestUIElement {
    pub(super) fn new(target: UITestTarget, commands: CommandQueue) -> Self {
        Self { target, commands }
    }

    pub fn item(mut self, key: impl Into<UITestKey>, element: impl Into<String>) -> Self {
        self.target.item = Some(UITestItem {
            key: key.into(),
            element: element.into(),
        });
        self
    }

    #[track_caller]
    pub fn pointer_down(&self) {
        self.enqueue(UITestAction::PointerDown);
    }
    #[track_caller]
    pub fn pointer_up(&self) {
        self.enqueue(UITestAction::PointerUp);
    }
    #[track_caller]
    pub fn move_pointer(&self) {
        self.enqueue(UITestAction::MovePointer);
    }
    #[track_caller]
    pub fn type_text(&self, text: impl Into<String>) {
        self.enqueue(UITestAction::TypeText { text: text.into() });
    }
    #[track_caller]
    pub fn key(&self, key: impl Into<String>, pressed: bool) {
        self.enqueue(UITestAction::Key {
            key: key.into(),
            pressed,
        });
    }
    #[track_caller]
    pub fn scroll(&self, x: f32, y: f32) {
        self.enqueue(UITestAction::Scroll { x, y });
    }

    #[track_caller]
    pub fn click(&self) {
        self.enqueue(UITestAction::Click);
    }
    #[track_caller]
    pub fn expect_text(&self, value: impl Into<String>) {
        self.enqueue(UITestAction::ExpectText { value: value.into() });
    }
    #[track_caller]
    pub fn expect_visible(&self, value: bool) {
        self.enqueue(UITestAction::ExpectVisible { value });
    }
    #[track_caller]
    pub fn expect_enabled(&self, value: bool) {
        self.enqueue(UITestAction::ExpectEnabled { value });
    }
    #[track_caller]
    pub fn expect_checked(&self, value: bool) {
        self.enqueue(UITestAction::ExpectChecked { value });
    }
    #[track_caller]
    fn enqueue(&self, action: UITestAction) {
        let caller = std::panic::Location::caller();
        self.commands.push(TestCommand::UI {
            target: self.target.clone(),
            action,
            source: Some(SourceLocation {
                file: caller.file().into(),
                line: caller.line(),
            }),
        });
    }
}

pub struct TestUIWindow {
    window: TestWindow,
    commands: CommandQueue,
}

impl TestUIWindow {
    pub(super) fn new(window: TestWindow, commands: CommandQueue) -> Self {
        Self { window, commands }
    }
    pub fn element(&self, element: impl Into<String>) -> TestUIElement {
        TestUIElement::new(
            UITestTarget::window(self.window.clone(), element),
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
