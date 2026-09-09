use crate::{FailureKind, TestCommand, TestFailure};
use serde::Serialize;

#[derive(Default)]
pub struct TestContext {
    pub(crate) commands: Vec<TestCommand>,
}

impl TestContext {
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
