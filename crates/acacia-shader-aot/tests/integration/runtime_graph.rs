//! Guardrail: acacia-shader-aot, acacia-shader-groups and every package's
//! `-shader-aot` crate are build-tool libraries and must never enter the
//! shipped runtime dependency graph. Parses `cargo metadata` and asserts
//! these crates are unreachable from acacia-runtime and
//! acacia-engine-packages via normal (non-dev, non-build) dependency edges.

use std::collections::{HashMap, HashSet, VecDeque};
use std::process::Command;

const RUNTIME_ROOTS: &[&str] = &["acacia-runtime", "acacia-engine-packages"];

fn is_shader_build_tool(name: &str) -> bool {
    matches!(name, "acacia-shader-groups" | "acacia-shader-test-support")
        || name.ends_with("-shader-aot")
}

#[test]
fn absent_from_shipped_runtime_graph() {
    // The graph spans every target, whose crates may be absent from this
    // host's cache, so Cargo may download them.
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--locked"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("failed to spawn cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let meta: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata output must be JSON");

    // Package id -> crate name.
    let mut names: HashMap<&str, &str> = HashMap::new();
    for package in meta["packages"].as_array().expect("packages array") {
        names.insert(
            package["id"].as_str().expect("package id"),
            package["name"].as_str().expect("package name"),
        );
    }

    // Package id -> normal-dependency package ids (dev and build edges are
    // not part of the shipped artifact).
    let mut normal_deps: HashMap<&str, Vec<&str>> = HashMap::new();
    for node in meta["resolve"]["nodes"].as_array().expect("resolve nodes") {
        let id = node["id"].as_str().expect("node id");
        let mut deps = Vec::new();
        for dep in node["deps"].as_array().expect("node deps") {
            let normal = dep["dep_kinds"]
                .as_array()
                .expect("dep_kinds")
                .iter()
                .any(|kind| kind["kind"].is_null());
            if normal {
                deps.push(dep["pkg"].as_str().expect("dep pkg id"));
            }
        }
        normal_deps.insert(id, deps);
    }

    for root_name in RUNTIME_ROOTS {
        let root_id = names
            .iter()
            .find(|(_, name)| **name == *root_name)
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("crate '{root_name}' not found in workspace metadata"));

        let mut seen: HashSet<&str> = HashSet::new();
        let mut queue: VecDeque<&str> = VecDeque::from([root_id]);
        while let Some(id) = queue.pop_front() {
            if !seen.insert(id) {
                continue;
            }
            let name = names.get(id).copied();
            assert!(
                !name.is_some_and(is_shader_build_tool),
                "{name:?} is reachable from '{root_name}' via normal dependencies; \
                 it is a build-tool library and must stay out of the shipped runtime graph"
            );
            if let Some(deps) = normal_deps.get(id) {
                queue.extend(deps.iter().copied());
            }
        }
    }
}
