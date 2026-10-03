use super::*;
use crate::verify::evidence::{EvidencePolicy, LibtestSelection, LibtestSuite};
use serde_json::{json, Value};

fn inventory() -> Value {
    json!({
        "rust-build-meta": {
            "target-directory": "/workspace/target",
            "platforms": {"host": {"platform": {"triple": current_host_triple().unwrap()}}}
        },
        "test-count": 2,
        "rust-suites": {"fixture": {
            "package-name": "fixture", "binary-id": "fixture", "binary-name": "fixture",
            "binary-path": "/workspace/target/debug/deps/fixture-0123456789abcdef", "kind": "lib", "status": "listed",
            "testcases": {
                "passes": {"kind": "test", "ignored": false, "filter-match": {"status": "matches"}},
                "ignored": {"kind": "test", "ignored": true, "filter-match": {"status": "mismatch", "reason": "ignored"}}
            }
        }}
    })
}

const XML: &str = r#"<testsuites tests="2" skipped="1" failures="0" errors="0"><testsuite name="fixture" tests="2" skipped="1" failures="0" errors="0"><testcase name="passes" classname="fixture"/><testcase name="ignored" classname="fixture"><skipped/></testcase></testsuite></testsuites>"#;

fn check(inventory: Value, xml: &str, success: bool) -> Result<String, String> {
    let policy = EvidencePolicy::nextest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new("fixture", CargoTestTarget::Lib)],
    );
    let bytes = serde_json::to_vec(&inventory).unwrap();
    qualify(
        policy.libtest_target().unwrap(),
        success,
        &[
            EvidenceArtifact {
                path: INVENTORY,
                bytes: &bytes,
            },
            EvidenceArtifact {
                path: JUNIT,
                bytes: xml.as_bytes(),
            },
        ],
    )
}

#[test]
fn reconciles_every_listed_test_with_its_junit_outcome() {
    assert!(check(inventory(), XML, true)
        .unwrap()
        .contains("1 executed"));
    for xml in [
        XML.replace("<testcase name=\"passes\" classname=\"fixture\"/>", ""),
        XML.replace(
            "<testcase name=\"passes\" classname=\"fixture\"/>",
            "<testcase name=\"passes\" classname=\"fixture\"><skipped/></testcase>",
        ),
        XML.replace(
            "<testcase name=\"passes\" classname=\"fixture\"/>",
            "<testcase name=\"passes\" classname=\"fixture\"><failure/></testcase>",
        ),
        XML.replace(
            "<testcase name=\"passes\" classname=\"fixture\"/>",
            "<testcase name=\"passes\" classname=\"fixture\"><flakyFailure/></testcase>",
        ),
        XML.replace("name=\"ignored\"", "name=\"passes\""),
        XML.replace("tests=\"2\"", "tests=\"3\""),
        XML.replace("classname=\"fixture\"", "classname=\"wrong\""),
        "<testsuites/>".into(),
    ] {
        assert!(check(inventory(), &xml, true).is_err(), "accepted {xml}");
    }
    assert!(check(inventory(), XML, false).is_err());
}

#[test]
fn rejects_wrong_suite_host_and_unmodeled_selection() {
    for (pointer, value) in [
        (
            "/rust-suites/fixture/binary-path",
            json!("/workspace/target/aarch64-apple-darwin/debug/deps/fixture-0123456789abcdef"),
        ),
        (
            "/rust-suites/fixture/binary-path",
            json!("/elsewhere/debug/deps/fixture-0123456789abcdef"),
        ),
        ("/rust-build-meta/target-directory", json!("/elsewhere")),
        ("/rust-build-meta/target-directory", Value::Null),
        ("/rust-suites/fixture/binary-name", json!("wrong")),
        ("/rust-suites/fixture/package-name", json!("wrong")),
        ("/rust-suites/fixture/status", json!("skipped")),
        ("/test-count", json!(0)),
        (
            "/rust-build-meta/platforms/host/platform/triple",
            json!("wrong-host"),
        ),
        (
            "/rust-suites/fixture/testcases/passes/filter-match",
            json!({"status":"mismatch", "reason":"expression"}),
        ),
        (
            "/rust-suites/fixture/testcases/passes/filter-match",
            json!({"status":"mismatch", "reason":"string"}),
        ),
    ] {
        let mut input = inventory();
        *input.pointer_mut(pointer).unwrap() = value;
        assert!(check(input, XML, true).is_err(), "accepted {pointer}");
    }
}
