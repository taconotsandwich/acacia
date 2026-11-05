use super::*;
use crate::{SourceLocation, TestLanguage, TestOptions};

mod attributes;
mod editor;
mod events;
mod execution;
mod failures;
mod fixtures;
mod images;
mod input;
mod recordings;
mod waits;
use std::sync::atomic::{AtomicUsize, Ordering};

static CONSTRUCTIONS: AtomicUsize = AtomicUsize::new(0);
struct AuthoredCase;
impl ScriptTest for AuthoredCase {
    fn resume(
        &mut self,
        _: &mut ScriptCtx<'_>,
        _: &mut TestContext,
    ) -> Result<TestStep, TestFailure> {
        Ok(TestStep::Complete)
    }
}

fn registration() -> TestRegistration {
    TestRegistration {
        descriptor: TestDescriptor {
            id: "registration::case".into(),
            name: "AuthoredCase".into(),
            language: TestLanguage::Rust,
            source: SourceLocation {
                file: file!().into(),
                line: line!(),
            },
            options: TestOptions::default(),
            covers: vec!["node.name".into()],
            parameters: Vec::new(),
        },
        create: || {
            CONSTRUCTIONS.fetch_add(1, Ordering::Relaxed);
            Box::new(AuthoredCase)
        },
    }
}

#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static AUTHORED: fn() -> TestRegistration = registration;

#[test]
fn linked_discovery_reads_metadata_without_constructing_cases() {
    let tests = discover().unwrap();
    assert!(
        tests
            .iter()
            .any(|test| test.id == "registration::case" && test.covers == ["node.name"])
    );
    assert_eq!(CONSTRUCTIONS.load(Ordering::Relaxed), 0);
    let error = discover_registrations([registration(), registration()]).unwrap_err();
    assert_eq!(error.kind, FailureKind::Setup);
    assert!(
        error
            .message
            .contains("duplicate test identity: registration::case")
    );
}

#[test]
fn authored_observations_and_attachments_retain_their_values_until_drained() {
    let mut context = TestContext::default();
    context.observe("position", [1, 2]).unwrap();
    context.attach_text("note.txt", "ready");
    let commands = context.drain_commands();
    assert_eq!(
        commands[0],
        crate::TestCommand::Observe {
            name: "position".into(),
            value: serde_json::json!([1, 2]),
        }
    );
    assert_eq!(
        commands[1],
        crate::TestCommand::AttachText {
            name: "note.txt".into(),
            text: "ready".into(),
        }
    );
    assert!(context.drain_commands().is_empty());
}
