use super::TestPhase;
use crate::{FailureKind, TestCommand, TestFailure};
use serde::Serialize;

#[derive(Default)]
pub struct TestContext {
    pub(crate) phase: TestPhase,
    pub(crate) frame: u64,
    pub(crate) fixed_tick: u64,
    pub(crate) commands: Vec<TestCommand>,
}

impl TestContext {
    pub fn phase(&self) -> TestPhase {
        self.phase
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn fixed_tick(&self) -> u64 {
        self.fixed_tick
    }
    pub fn observe<T: Serialize>(
        &mut self,
        name: impl Into<String>,
        value: T,
    ) -> Result<(), TestFailure> {
        let value = serde_json::to_value(value).map_err(|error| {
            TestFailure::new(
                FailureKind::Script,
                format!("cannot serialize observation: {error}"),
            )
        })?;
        self.commands.push(TestCommand::Observe {
            name: name.into(),
            value,
        });
        Ok(())
    }

    pub fn expect_log(&mut self, message: impl Into<String>, count: u32) {
        self.commands.push(TestCommand::ExpectLog {
            message: message.into(),
            count,
        });
    }

    pub fn attach_text(&mut self, name: impl Into<String>, text: impl Into<String>) {
        self.commands.push(TestCommand::AttachText {
            name: name.into(),
            text: text.into(),
        });
    }

    pub fn attach_file(&mut self, name: impl Into<String>, path: impl Into<String>) {
        self.commands.push(TestCommand::AttachFile {
            name: name.into(),
            path: path.into(),
        });
    }
}
