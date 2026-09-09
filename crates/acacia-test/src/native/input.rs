use super::context::CommandQueue;
use crate::TestCommand;

#[derive(Default)]
pub struct TestInput {
    commands: CommandQueue,
}

impl TestInput {
    pub(super) fn new(commands: CommandQueue) -> Self {
        Self { commands }
    }
    fn enqueue(&mut self, command: TestCommand) {
        self.commands.push(command);
    }

    pub fn press(&mut self, key: impl Into<String>) {
        self.enqueue(TestCommand::Press { key: key.into() });
    }
    pub fn release(&mut self, key: impl Into<String>) {
        self.enqueue(TestCommand::Release { key: key.into() });
    }
    pub fn type_text(&mut self, text: impl Into<String>) {
        self.enqueue(TestCommand::TypeText { text: text.into() });
    }
    pub fn move_pointer(&mut self, x: f32, y: f32) {
        self.enqueue(TestCommand::MovePointer { x, y });
    }
    pub fn press_mouse(&mut self, button: impl Into<String>) {
        self.enqueue(TestCommand::PressMouse {
            button: button.into(),
        });
    }
    pub fn release_mouse(&mut self, button: impl Into<String>) {
        self.enqueue(TestCommand::ReleaseMouse {
            button: button.into(),
        });
    }
    pub fn scroll(&mut self, x: f32, y: f32) {
        self.enqueue(TestCommand::Scroll { x, y });
    }
    pub fn set_gamepad_button(&mut self, device: u32, button: u32, pressed: bool) {
        self.enqueue(TestCommand::SetGamepadButton {
            device,
            button,
            pressed,
        });
    }
    pub fn set_gamepad_axis(&mut self, device: u32, axis: u32, value: f32) {
        self.enqueue(TestCommand::SetGamepadAxis {
            device,
            axis,
            value,
        });
    }
    pub fn release_all(&mut self) {
        self.enqueue(TestCommand::ReleaseAll);
    }
}
