use super::*;

type NodeSpec<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str]);

fn id(repr: &str) -> PackageId {
    PackageId {
        repr: repr.to_string(),
    }
}

fn metadata(packages: &[(&str, &str)], nodes: &[NodeSpec<'_>]) -> Metadata {
    let packages = packages
        .iter()
        .map(|(id, name)| {
            serde_json::json!({
                "name": name,
                "version": "0.0.0",
                "id": id,
                "dependencies": [],
                "targets": [],
                "features": {},
                "manifest_path": format!("/{name}/Cargo.toml"),
            })
        })
        .collect::<Vec<_>>();
    let nodes = nodes
        .iter()
        .map(|(id, deps, features)| {
            let deps = deps
                .iter()
                .map(|(pkg, kind)| {
                    serde_json::json!({
                        "name": pkg,
                        "pkg": pkg,
                        "dep_kinds": [{
                            "kind": (!kind.is_empty()).then_some(*kind),
                            "target": null,
                        }],
                    })
                })
                .collect::<Vec<_>>();
            serde_json::json!({
                "id": id,
                "deps": deps,
                "dependencies": [],
                "features": features,
            })
        })
        .collect::<Vec<_>>();
    serde_json::from_value(serde_json::json!({
        "packages": packages,
        "workspace_members": [],
        "resolve": { "nodes": nodes, "root": null },
        "workspace_root": "/",
        "target_directory": "/target",
        "version": 1,
    }))
    .unwrap()
}

#[test]
fn direct_dependency_uses_resolved_package_identity_not_dependency_key() {
    let graph = metadata(
        &[("plugin", "gameplay"), ("scripts", "acacia-script-rs")],
        &[("plugin", &[("scripts", "")], &[]), ("scripts", &[], &[])],
    );
    assert!(has_direct_normal_dependency(&graph, &id("plugin"), "acacia-script-rs").unwrap());
}

#[test]
fn build_only_script_dependency_is_not_a_script_host() {
    let graph = metadata(
        &[("plugin", "gameplay"), ("scripts", "acacia-script-rs")],
        &[
            ("plugin", &[("scripts", "build")], &[]),
            ("scripts", &[], &[]),
        ],
    );
    assert!(!has_direct_normal_dependency(&graph, &id("plugin"), "acacia-script-rs").unwrap());
}

#[test]
fn cargo_metadata_detects_a_renamed_target_specific_script_dependency() {
    let directory = tempfile::tempdir().unwrap();
    let plugin = directory.path().join("plugin");
    let scripts = directory.path().join("scripts");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(scripts.join("src")).unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "").unwrap();
    std::fs::write(scripts.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        scripts.join("Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[workspace]\n",
    )
    .unwrap();
    let plugin_manifest = "\
[package]
name = \"gameplay\"
version = \"0.0.0\"
edition = \"2021\"
[workspace]
[target.'cfg(target_os = \"macos\")'.dependencies]
script-api = { package = \"acacia-script-rs\", path = \"../scripts\" }
";
    std::fs::write(plugin.join("Cargo.toml"), plugin_manifest).unwrap();
    let parsed = toml::from_str(plugin_manifest).unwrap();

    assert!(plugin_directly_depends_on_rust_scripts(
        &plugin,
        "gameplay",
        &parsed,
        TargetPlatform::MacOS,
        false,
    )
    .unwrap());
    assert!(!plugin_directly_depends_on_rust_scripts(
        &plugin,
        "gameplay",
        &parsed,
        TargetPlatform::Linux,
        false,
    )
    .unwrap());
}

#[test]
fn release_graph_rejects_normal_widening_but_ignores_build_tools() {
    let valid = metadata(
        &[
            ("host", "acacia-runtime-host"),
            ("gpu", "acacia-gpu"),
            ("metal", "acacia-rhi-metal"),
            ("tool", "acacia-editor-cli"),
        ],
        &[
            ("host", &[("gpu", ""), ("tool", "build")], &[]),
            ("gpu", &[("metal", "")], &[]),
            ("metal", &[], &[]),
            ("tool", &[], &["authoring"]),
        ],
    );
    let host_id = id("host");
    validate_release_graph(&valid, &host_id, TargetPlatform::MacOS).unwrap();

    let widened = metadata(
        &[
            ("host", "acacia-runtime-host"),
            ("app", "acacia-app"),
            ("loader", "libloading"),
        ],
        &[
            ("host", &[("app", "")], &[]),
            ("app", &[("loader", "")], &["native-plugin-dylib"]),
            ("loader", &[], &[]),
        ],
    );
    assert!(validate_release_graph(&widened, &host_id, TargetPlatform::MacOS).is_err());
}

#[test]
fn release_graph_requires_the_platform_backend_for_gpu() {
    let graph = metadata(
        &[
            ("host", "acacia-runtime-host"),
            ("gpu", "acacia-gpu"),
            ("wgpu", "acacia-rhi-wgpu"),
        ],
        &[
            ("host", &[("gpu", "")], &[]),
            ("gpu", &[("wgpu", "")], &[]),
            ("wgpu", &[], &[]),
        ],
    );
    let host_id = id("host");
    assert!(validate_release_graph(&graph, &host_id, TargetPlatform::MacOS).is_err());
    validate_release_graph(&graph, &host_id, TargetPlatform::Linux).unwrap();
    validate_release_graph(&graph, &host_id, TargetPlatform::Ios).unwrap();
}
