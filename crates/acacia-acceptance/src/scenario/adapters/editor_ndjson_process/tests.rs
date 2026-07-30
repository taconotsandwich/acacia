use std::{
    io::{BufReader, Cursor},
    path::Path,
    sync::{LazyLock, Mutex},
};

use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

use super::*;
use crate::{
    contract::runner_capability, identify_fixture_directory_source, CapabilityPreflightOutcome,
    CapabilityProbeFacts, FixtureSourceKind, GherkinScenarioId, ProcessContainmentGuarantee,
    ScenarioExecutionId,
};

static ENVIRONMENT_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
const SNAPSHOT_API: &str = "Acacia.Editor.Headless.Snapshot";

#[test]
fn response_reader_accepts_one_bounded_newline_terminated_value() {
    let mut reader = BufReader::new(Cursor::new(b"{\"value\":null}\n"));
    assert_eq!(read_response_line(&mut reader).unwrap(), "{\"value\":null}");
}

#[test]
fn response_reader_rejects_noncanonical_boundaries() {
    for (bytes, expected) in [
        (&b"\n"[..], "empty response line"),
        (&b"{}"[..], "not newline-terminated"),
        (&b"\xff\n"[..], "not UTF-8"),
    ] {
        let mut reader = BufReader::new(Cursor::new(bytes));
        assert!(
            read_response_line(&mut reader)
                .unwrap_err()
                .contains(expected),
            "{expected}"
        );
    }

    let mut oversized = vec![b'x'; MAX_RESPONSE_BYTES as usize + 1];
    oversized.push(b'\n');
    let mut reader = BufReader::new(Cursor::new(oversized));
    assert!(read_response_line(&mut reader)
        .unwrap_err()
        .contains("exceeds"));
}

fn capability_decision() -> CapabilityExecutionDecision {
    let execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("editor-ndjson-adapter-test-001").unwrap(),
    );
    let operating_system = std::env::consts::OS.to_owned();
    let architecture = std::env::consts::ARCH.to_owned();
    let unix_host = CapabilityProbeLease::from_unix_editor_host_probe(
        "editor-ndjson-unix-host",
        CapabilityProbeFacts::UnixEditorHost {
            operating_system: operating_system.clone(),
            architecture: architecture.clone(),
        },
        operating_system,
        architecture,
    )
    .unwrap();
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test(
        "editor-ndjson-containment",
        || Some(ProcessContainmentGuarantee::CompleteDescendantTree),
    );
    CapabilityExecutionDecision::for_test(
        execution_id,
        vec![
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::UnixEditorHost),
                probe: unix_host,
            },
            CapabilityPreflightOutcome::Available {
                requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                probe: containment,
            },
        ],
    )
}

#[test]
fn adapter_owns_one_independent_long_lived_editor_process() {
    let _environment_lock = ENVIRONMENT_LOCK.lock().unwrap();
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let identity = identify_fixture_directory_source(
        "editor_authoring",
        FixtureSourceKind::Local,
        &manifest_dir.join("tests/fixtures"),
        &manifest_dir.join("../../samples"),
    )
    .unwrap();
    let mut processes = ScenarioProcessRegistry::default();
    let mut resources = ScenarioAdapterResources::default();
    let adapter = EditorNdjsonProcessAdapter::install(
        ClockControl::None,
        RandomnessControl::None,
        &identity,
        &capability_decision(),
        &mut processes,
        &mut resources,
    )
    .unwrap();
    let project_root = adapter.filesystem_root().to_owned();

    let installation = adapter.installation();
    assert_eq!(installation.adapter(), ScenarioAdapter::EditorNdjsonProcess);
    assert_eq!(installation.filesystem_root(), project_root);
    assert_eq!(installation.clock(), InstalledClockControl::None);
    assert_eq!(installation.randomness(), InstalledRandomnessControl::None);
    assert_ne!(project_root, identity.source_path);
    adapter.validate_executables().unwrap();

    let response = adapter
        .request(&mut processes, &EditorHostRequest::new(SNAPSHOT_API))
        .unwrap();
    assert_eq!(response.error, None);
    assert_eq!(response.message, "");
    assert!(response.refresh_hints.is_empty());
    assert!(matches!(response.value, Some(EditorHostValue::Object(_))));
    assert!(!processes
        .root_has_exited(adapter.state.borrow().process)
        .unwrap());

    adapter.finish(&mut processes).unwrap();
    let terminate = processes.terminate_all();
    assert!(terminate.failures.is_empty(), "{:?}", terminate.failures);
    let reap = processes.reap_all();
    assert!(reap.failures.is_empty(), "{:?}", reap.failures);
    assert!(processes.all_reaped());
    let close = resources.close_all();
    assert!(close.failures.is_empty(), "{:?}", close.failures);
    assert!(resources.all_closed());
    assert!(!project_root.exists());
    identity.validate_current_source().unwrap();
}
