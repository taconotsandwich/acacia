use std::collections::BTreeMap;

use acacia_app::{App, ControlledClock};
use acacia_ecs::{Name, World};
use acacia_runtime::NativeScriptHost;
use acacia_script_fields::PendingScriptFields;
use acacia_script_host::reference::NodeRef;
use acacia_test::{FailureKind, TestFailure, TestHost, TestResult, TestStatus, native};

use super::ApplicationHost;
use crate::{Host, TestSession, evidence::Evidence};

/// Run a registered Rust case in a constructed application, using the same
/// command processing, evidence, frame budgets and teardown as the Player.
pub async fn run_native(
    mut app: App,
    id: &str,
    aliases: BTreeMap<String, NodeRef>,
    evidence: Evidence,
) -> Result<TestResult, TestFailure> {
    let setup = |message: String| TestFailure::new(FailureKind::Setup, message);
    let descriptor = native::discover().and_then(|tests| {
        let descriptor = tests
            .into_iter()
            .find(|test| test.id == id)
            .ok_or_else(|| setup(format!("unknown application test: {id}")))?;
        if descriptor.options.host != TestHost::App {
            return Err(setup("constructed applications require an App test".into()));
        }
        Ok(descriptor)
    });
    let descriptor = match descriptor {
        Ok(descriptor) => descriptor,
        Err(mut failure) => {
            if let Err(error) = app.shutdown() {
                failure.message.push_str(&format!("; shutdown: {error}"));
            }
            return Err(failure);
        }
    };
    evidence.install(&mut app);
    let mut host = ApplicationHost::new(
        app,
        ControlledClock {
            frame_delta_secs: descriptor.options.frame_delta_secs,
            fixed_delta_secs: descriptor.options.fixed_delta_secs,
        },
        descriptor.options.presentation,
    )?;
    let app = host.app.as_mut().expect("application was just installed");
    let prepared = if NativeScriptHost::registry(app).is_none() {
        NativeScriptHost::wire(app).map_err(|error| setup(error.to_string()))
    } else {
        Ok(())
    }
    .and_then(|()| native::begin(id, aliases.clone(), descriptor.options));
    let descriptor = match prepared {
        Ok(descriptor) => descriptor,
        Err(mut failure) => {
            if let Err(error) = host.shutdown() {
                failure.message.push_str(&format!("; shutdown: {error}"));
            }
            return Err(failure);
        }
    };
    let app = host.app.as_mut().expect("application is active");
    append_driver(&mut app.world);
    let attached = NativeScriptHost::attach_authored(app)
        .map_err(|error| setup(error.to_string()))
        .and_then(|()| native::install_gameplay_fault_observer(&mut app.world));
    if let Err(mut failure) = attached {
        native::cancel();
        if let Err(error) = host.shutdown() {
            failure.message.push_str(&format!("; shutdown: {error}"));
        }
        if let Err(error) = native::clear() {
            failure.message.push_str(&format!("; native cleanup: {error}"));
        }
        return Err(failure);
    }
    let mut session = TestSession::new(descriptor, evidence, aliases);
    while session.advance(&mut host).await.status == TestStatus::Running {}
    Ok(session.finish(&mut host, false).await)
}

pub(crate) fn append_driver(world: &mut World) {
    PendingScriptFields::register(world);
    Name::register(world);
    let driver = world.spawn();
    world.assign_id(driver);
    world.add_component(driver, Name("AcaciaTestDriver".into()));
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        native::NATIVE_TEST_DRIVER_NAME.into(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).expect("an empty table always encodes"),
    );
    world.add_component(driver, pending);
}

#[cfg(test)]
#[path = "../tests/native.rs"]
mod tests;
