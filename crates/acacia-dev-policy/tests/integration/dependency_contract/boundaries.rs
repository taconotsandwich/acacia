use std::collections::BTreeSet;

use cargo_metadata::{DependencyKind, Package};

use super::workspace_graph::{metadata, workspace_member};

/// Crates a package must not declare as a normal or build dependency, with
/// every feature on. A name matches one crate exactly; a prefix matches every
/// crate whose name starts with it. Dev dependencies never reach a player or a
/// managed surface, so a test build may author what it runs.
struct Boundary {
    package: &'static str,
    names: &'static [&'static str],
    prefixes: &'static [&'static str],
    why: &'static str,
}

const BOUNDARIES: &[Boundary] = &[
    Boundary {
        package: "acacia-graph-view-ui",
        names: &["acacia-graph", "acacia-graph-view-build", "acacia-import"],
        prefixes: &["acacia-editor", "acacia-scripting"],
        why: "the runtime UI projection excludes authoring, the encoder and scripting",
    },
    Boundary {
        package: "acacia-graph-view",
        names: &["acacia-graph", "acacia-graph-view-build", "toml", "toml_edit"],
        prefixes: &[],
        why: "the runtime view only decodes",
    },
    Boundary {
        package: "acacia-graph",
        names: &[],
        prefixes: &[
            "acacia-runtime",
            "acacia-scripting",
            "acacia-bindgen",
            "acacia-editor",
            "acacia-import",
            "acacia-ui",
        ],
        why: "the authoring core is renderer, editor and runtime neutral",
    },
    Boundary {
        package: "acacia-ui-core",
        names: &[],
        prefixes: &[
            "acacia-render",
            "acacia-gpu",
            "acacia-input",
            "acacia-window",
            "acacia-ui-paint",
        ],
        why: "ui-core stays free of render, window, input and GPU crates",
    },
    Boundary {
        package: "acacia-runtime",
        names: &["acacia-graph"],
        prefixes: &[],
        why: "a player does not link graph authoring",
    },
    Boundary {
        package: "acacia-script-cs",
        names: &["acacia-graph"],
        prefixes: &[],
        why: "the managed surface does not link graph authoring",
    },
    Boundary {
        package: "acacia-script-host",
        names: &["acacia-graph"],
        prefixes: &[],
        why: "the script host does not link graph authoring",
    },
    Boundary {
        package: "acacia-script-rs",
        names: &["acacia-graph"],
        prefixes: &[],
        why: "the Rust script surface does not link graph authoring",
    },
    Boundary {
        package: "acacia-scripting-core",
        names: &["acacia-graph"],
        prefixes: &[],
        why: "the scripting core does not link graph authoring",
    },
    Boundary {
        package: "acacia-scripting-ffi",
        names: &["acacia-graph"],
        prefixes: &[],
        why: "the scripting C ABI does not link graph authoring",
    },
];

/// The dependencies a package gains from exactly `features`, with default
/// features off: what must be present and what must stay absent.
struct FeatureGate {
    package: &'static str,
    features: &'static [&'static str],
    present: &'static [&'static str],
    absent: &'static [&'static str],
}

const FEATURE_GATES: &[FeatureGate] = &[
    FeatureGate {
        package: "acacia-shader",
        features: &[],
        present: &[],
        absent: &["acacia-graph", "naga", "xxhash-rust"],
    },
    FeatureGate {
        package: "acacia-shader",
        features: &["authoring"],
        present: &["naga", "xxhash-rust"],
        absent: &["acacia-graph"],
    },
    FeatureGate {
        package: "acacia-shader",
        features: &["graph-authoring"],
        present: &["acacia-graph", "naga", "xxhash-rust"],
        absent: &[],
    },
];

fn package(name: &str) -> &'static Package {
    let metadata = metadata();
    let id = workspace_member(metadata, name);
    metadata
        .packages
        .iter()
        .find(|package| package.id == id)
        .unwrap_or_else(|| panic!("{name} in cargo metadata"))
}

fn direct_dependencies(package: &Package) -> BTreeSet<&str> {
    package
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind != DependencyKind::Development)
        .map(|dependency| dependency.name.as_str())
        .collect()
}

/// The optional dependencies `features` switch on, following feature
/// forwarding. `dep:x`, `x/feature` and a bare optional `x` enable `x`; `x?/feature`
/// only configures it.
fn dependencies_enabled_by(package: &Package, features: &[&str]) -> BTreeSet<String> {
    let mut enabled_features = BTreeSet::new();
    let mut enabled_dependencies = BTreeSet::new();
    let mut pending: Vec<String> = features.iter().map(|feature| (*feature).to_owned()).collect();
    while let Some(entry) = pending.pop() {
        if let Some(dependency) = entry.strip_prefix("dep:") {
            enabled_dependencies.insert(dependency.to_owned());
        } else if let Some((dependency, _)) = entry.split_once('/') {
            if !dependency.ends_with('?') {
                enabled_dependencies.insert(dependency.to_owned());
            }
        } else if let Some(members) = package.features.get(&entry) {
            if enabled_features.insert(entry.clone()) {
                pending.extend(members.iter().cloned());
            }
        } else {
            enabled_dependencies.insert(entry);
        }
    }
    let unconditional = package
        .dependencies
        .iter()
        .filter(|dependency| dependency.kind != DependencyKind::Development && !dependency.optional)
        .map(|dependency| dependency.name.clone());
    unconditional.chain(enabled_dependencies).collect()
}

#[test]
fn crates_keep_their_forbidden_dependencies_out() {
    for boundary in BOUNDARIES {
        let dependencies = direct_dependencies(package(boundary.package));
        assert!(
            !dependencies.is_empty(),
            "{} declares no dependency, so this boundary would judge nothing",
            boundary.package
        );
        for name in boundary.names {
            assert!(
                !dependencies.contains(name),
                "{} depends on {name}: {}",
                boundary.package,
                boundary.why
            );
        }
        for prefix in boundary.prefixes {
            let found: Vec<_> = dependencies.iter().filter(|name| name.starts_with(prefix)).collect();
            assert!(
                found.is_empty(),
                "{} depends on {found:?}: {}",
                boundary.package,
                boundary.why
            );
        }
    }
}

#[test]
fn feature_gates_pull_in_only_their_dependencies() {
    for gate in FEATURE_GATES {
        let package = package(gate.package);
        let enabled = dependencies_enabled_by(package, gate.features);
        for name in gate.present {
            assert!(
                enabled.contains(*name),
                "{} with features {:?} must pull in {name}: {enabled:?}",
                gate.package,
                gate.features
            );
        }
        for name in gate.absent {
            assert!(
                !enabled.contains(*name),
                "{} with features {:?} must not pull in {name}: {enabled:?}",
                gate.package,
                gate.features
            );
        }
    }
}

#[test]
fn ui_api_descriptor_names_no_graph_authoring() {
    let path = metadata().workspace_root.join("crates/acacia-bindgen/api/ui.toml");
    let descriptor: toml::Value =
        toml::from_str(&std::fs::read_to_string(path.as_std_path()).expect("read ui.toml")).expect("ui.toml is TOML");
    let mut names = Vec::new();
    collect_strings(&descriptor, &mut names);
    assert!(!names.is_empty(), "the UI API descriptor lists its types");
    for name in names {
        assert!(
            !name.contains("Acacia.Engine.Graph") && !name.contains("GraphDocument"),
            "the UI API descriptor names graph authoring: {name}"
        );
    }
}

fn collect_strings(value: &toml::Value, found: &mut Vec<String>) {
    match value {
        toml::Value::String(text) => found.push(text.clone()),
        toml::Value::Array(items) => items.iter().for_each(|item| collect_strings(item, found)),
        toml::Value::Table(table) => {
            for (key, item) in table {
                found.push(key.clone());
                collect_strings(item, found);
            }
        }
        _ => {}
    }
}
