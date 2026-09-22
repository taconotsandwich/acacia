mod context;
mod driver;
mod events;
mod expect;
mod faults;
mod input;
mod metadata;
mod ui;
use crate::{FailureKind, SourceLocation, TestDescriptor, TestFailure, TestLanguage, TestOptions};
use acacia_script_rs::ScriptCtx;
pub use context::{Fixture, TestContext};
pub use driver::{
    begin, cancel, clear, drain_commands, install_editor_host, snapshot, NativeTestSnapshot,
    NATIVE_TEST_DRIVER_NAME,
};
pub use events::{EventProbe, ObservedEvent};
pub use expect::Expect;
pub use faults::{
    clear_gameplay_fault_observer, drain_gameplay_faults, install_gameplay_fault_observer,
};
pub use input::TestInput;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
pub use ui::{TestUiElement, TestUiWindow};

pub type EditorRouteCallback =
    std::rc::Rc<dyn Fn(&str, serde_json::Value) -> Result<serde_json::Value, TestFailure>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TestStep {
    WaitFrames(u64),
    WaitFixedTicks(u64),
    Complete,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TestPhase {
    #[default]
    Update,
    FixedUpdate,
    Teardown,
}

pub trait ScriptTest: 'static {
    fn before_each(
        &mut self,
        _cx: &mut ScriptCtx<'_>,
        _test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        Ok(())
    }

    fn after_each(
        &mut self,
        _cx: &mut ScriptCtx<'_>,
        _test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        Ok(())
    }

    fn resume(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<TestStep, TestFailure>;
}

pub struct TestRegistration {
    pub descriptor: TestDescriptor,
    pub create: fn() -> Box<dyn ScriptTest>,
}

#[linkme::distributed_slice]
pub static TEST_REGISTRATIONS: [fn() -> TestRegistration];

pub fn discover() -> Result<Vec<TestDescriptor>, TestFailure> {
    discover_registrations(TEST_REGISTRATIONS.iter().map(|build| build()))
}

fn discover_registrations(
    registrations: impl IntoIterator<Item = TestRegistration>,
) -> Result<Vec<TestDescriptor>, TestFailure> {
    let mut identities = BTreeSet::new();
    let mut descriptors = Vec::new();
    for registration in registrations {
        let descriptor = registration.descriptor;
        descriptor
            .validate()
            .map_err(|message| TestFailure::new(FailureKind::Setup, message))?;
        if !identities.insert(descriptor.id.clone()) {
            return Err(TestFailure::new(
                FailureKind::Setup,
                format!("duplicate test identity: {}", descriptor.id),
            ));
        }
        descriptors.push(descriptor);
    }
    descriptors.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(descriptors)
}

#[doc(hidden)]
pub fn registration_descriptor(
    id: &str,
    name: &str,
    file: &str,
    line: u32,
    options: TestOptions,
    covers: &[&str],
    parameters: Map<String, Value>,
) -> TestDescriptor {
    TestDescriptor {
        id: id.to_owned(),
        name: name.to_owned(),
        language: TestLanguage::Rust,
        source: SourceLocation {
            file: file.to_owned(),
            line,
        },
        options,
        covers: covers.iter().map(|name| (*name).to_owned()).collect(),
        parameters: if parameters.is_empty() {
            Vec::new()
        } else {
            vec![Value::Object(parameters)]
        },
    }
}

#[doc(hidden)]
pub mod __private {
    pub use super::metadata::parameter;
    pub use linkme;
    pub use serde_json;
}

#[cfg(test)]
#[path = "../tests/native/mod.rs"]
mod tests;
