use super::qualify;
use serde_json::{Value, json};

use acacia_dev_support::dev_tools::PINS;

fn passing() -> Value {
    json!({
        "metadata": {"version": "1.0", "kani_version": PINS.kani_verifier, "target": acacia_dev_support::cargo_target::current_host_triple().unwrap()},
        "tools": {"kani": PINS.kani_verifier, "rustc": crate::kani::RUSTC_VERSION, "cbmc": "6.11.0 (cbmc-6.11.0)", "goto_cc": "clang", "goto_instrument": "6.11.0 (cbmc-6.11.0)", "solvers": [{"name": "cadical"}]},
        "harness_metadata": [{"pretty_name": "proof", "source": {"file": "proofs.rs"}, "attributes": {"kind": "Proof", "should_panic": false}, "has_loop_contracts": false, "is_automatically_generated": false}],
        "verification_results": {
            "summary": {"total_harnesses": 1, "executed": 1, "status": "completed", "successful": 1, "failed": 0},
            "results": [{"harness_id": "proof", "status": "Success", "checks": [
                {"category": "assertion", "function": "proof", "location": {"file": "proofs.rs"}, "description": "assertion failed: the required invariant", "status": "Success"},
                {"category": "cover", "function": "proof", "location": {"file": "proofs.rs"}, "description": "proof input is reachable", "status": "Satisfied"}
            ]}]
        }
    })
}

fn check(value: &Value) -> Result<(), String> {
    qualify(&serde_json::to_vec(value).unwrap(), &["proof"])
}

#[test]
fn accepts_complete_proof_and_rejects_failed_unknown_or_vacuous_checks() {
    assert!(check(&passing()).is_ok());
    for status in ["Failure", "Undetermined", "Unknown", "Unsatisfied", "Error"] {
        let mut report = passing();
        report["verification_results"]["results"][0]["checks"][0]["status"] = json!(status);
        assert!(check(&report).is_err(), "{status}");
    }
    let mut report = passing();
    report["verification_results"]["results"][0]["checks"][0]["status"] = json!("Unreachable");
    assert!(check(&report).is_err());
    let mut report = passing();
    report["verification_results"]["results"][0]["checks"][1]["status"] = json!("Unsatisfied");
    assert!(check(&report).is_err());
}

#[test]
fn a_macro_defined_harness_is_judged_by_its_checks_in_the_expanding_file() {
    let mut report = passing();
    report["harness_metadata"][0]["source"]["file"] = json!("proof_macros.rs");
    assert!(check(&report).is_ok());
}

#[test]
fn checks_of_another_function_do_not_count_for_a_harness() {
    for index in [0, 1] {
        let mut report = passing();
        report["verification_results"]["results"][0]["checks"][index]["function"] = json!("callee");
        assert!(check(&report).is_err(), "{index}");
    }
}

#[test]
fn rejects_partial_duplicate_and_wrong_harness_results() {
    for path in ["/verification_results/results", "/harness_metadata"] {
        let mut report = passing();
        *report.pointer_mut(path).unwrap() = json!([]);
        assert!(check(&report).is_err());
        let mut report = passing();
        let array = report.pointer_mut(path).unwrap().as_array_mut().unwrap();
        array.push(array[0].clone());
        assert!(check(&report).is_err());
    }
    for (path, replacement) in [
        ("/verification_results/summary/status", json!("interrupted")),
        ("/verification_results/summary/successful", json!(0)),
        ("/verification_results/summary/executed", json!(0)),
        ("/verification_results/results/0/status", json!("Timeout")),
        ("/verification_results/results/0/harness_id", json!("other")),
        ("/harness_metadata/0/pretty_name", json!("other")),
        ("/harness_metadata/0/attributes/should_panic", json!(true)),
        ("/harness_metadata/0/has_loop_contracts", json!(true)),
    ] {
        let mut report = passing();
        *report.pointer_mut(path).unwrap() = replacement;
        assert!(check(&report).is_err(), "{path}");
    }
    assert!(qualify(&serde_json::to_vec(&passing()).unwrap(), &[]).is_err());
}

#[test]
fn rejects_missing_and_mismatched_toolchain_provenance() {
    for path in [
        "/metadata/version",
        "/metadata/kani_version",
        "/metadata/target",
        "/tools/kani",
        "/tools/rustc",
        "/tools/cbmc",
        "/tools/goto_cc",
        "/tools/goto_instrument",
        "/tools/solvers/0/name",
    ] {
        let mut report = passing();
        *report.pointer_mut(path).unwrap() = json!("");
        assert!(check(&report).is_err(), "{path}");
    }
    assert!(qualify(b"truncated", &["proof"]).is_err());
}

#[test]
fn proof_step_is_fresh_artifact_bearing_and_bound_to_exact_command() {
    assert_eq!(
        acacia_dev_catalog::step_catalog::recipe_lines("kani.classification"),
        [
            format!("rm -f {}", crate::kani::ARTIFACT),
            "cargo run -p acacia-dev-formal --locked -- kani".to_owned(),
        ]
    );
}

#[test]
fn allocator_assertions_cannot_replace_harness_invariants() {
    let mut report = passing();
    report["verification_results"]["results"][0]["checks"][0]["function"] = json!("malloc");
    assert!(check(&report).is_err());
    let mut report = passing();
    report["verification_results"]["results"][0]["checks"][0]["description"] = json!("index out of bounds");
    assert!(check(&report).is_err());
}
