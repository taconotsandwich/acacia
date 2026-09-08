use super::*;
use alloc::{
    format,
    string::{String, ToString},
};

#[test]
fn serialized_identity_rejects_missing_or_malformed_provenance() {
    let commit = "a".repeat(40);
    for encoded in [
        format!(r#"{{"version":"0.1.0","commit":"{commit}"}}"#),
        r#"{"version":"0.1.0","commit":"abc","dirty":false}"#.into(),
        format!(r#"{{"version":"","commit":"{commit}","dirty":false}}"#),
        format!(r#"{{"version":"0.1.0","commit":"{commit}","dirty":false,"extra":1}}"#),
    ] {
        assert!(serde_json::from_str::<EngineBuildIdentity>(&encoded).is_err());
    }
}

#[test]
fn full_identity_round_trips_and_display_marks_local_changes() {
    let identity = EngineBuildIdentity::new("0.1.0".into(), "b".repeat(64), true).unwrap();
    let encoded = serde_json::to_string(&identity).unwrap();
    assert_eq!(
        serde_json::from_str::<EngineBuildIdentity>(&encoded).unwrap(),
        identity
    );
    assert_eq!(identity.to_string(), "0.1.0 (bbbbbbbbbbbb, dirty)");
}

#[test]
fn compiled_identity_is_valid_without_runtime_source_discovery() {
    let identity = compiled();
    assert_eq!(identity.version(), ENGINE_VERSION);
    assert!(matches!(identity.commit().len(), 40 | 64));
}

#[test]
fn installed_artifact_reads_its_stamp_without_git_or_environment_overrides() {
    let temp = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "tests::installed_identity_child", "--nocapture"])
        .current_dir(temp.path())
        .env("PATH", "")
        .env(ENGINE_IDENTITY_ENV, "{}")
        .env(
            "ACACIA_TEST_EXPECTED_IDENTITY",
            serde_json::to_string(&compiled()).unwrap(),
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn installed_identity_child() {
    if let Ok(expected) = std::env::var("ACACIA_TEST_EXPECTED_IDENTITY") {
        assert_eq!(serde_json::to_string(&compiled()).unwrap(), expected);
    }
}

#[cfg(feature = "capture")]
#[path = "tests/capture.rs"]
mod capture;

#[path = "tests/diagnostics.rs"]
mod diagnostics;
