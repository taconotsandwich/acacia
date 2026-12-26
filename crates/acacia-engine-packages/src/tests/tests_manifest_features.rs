#[test]
fn catalog_runtime_features_are_declared_and_link_package_ffi() {
    let runtime_manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../acacia-runtime/Cargo.toml");
    let runtime_manifest =
        crate::feature_sync::cargo_manifest::read_cargo_manifest_info(&runtime_manifest_path).unwrap();

    for feature in catalog_runtime_features() {
        let runtime_entries = runtime_manifest
            .features
            .get(feature)
            .unwrap_or_else(|| panic!("acacia-runtime must declare catalog runtime feature {feature}"));
        if feature == "scripting" || feature == "scripting-rs" {
            continue;
        }

        let spec = catalog()
            .iter()
            .find(|spec| spec.runtime_features.contains(&feature))
            .expect("a runtime feature belongs to a catalog package");
        for ffi_crate in spec
            .crates
            .iter()
            .filter(|name| name.ends_with("-ffi") && **name != "acacia-scripting-ffi" && **name != "acacia-editor-ffi")
        {
            let entry = format!("dep:{ffi_crate}");
            assert!(
                spec.runtime_feature_entries.iter().any(|actual| *actual == entry),
                "acacia-runtime feature {feature} must link its package's {ffi_crate}"
            );
            assert!(
                runtime_entries.iter().any(|actual| actual == &entry),
                "acacia-runtime feature {feature} must link its package's {ffi_crate}"
            );
        }
    }
}

#[test]
fn catalog_server_runtime_features_are_declared_by_the_runtime() {
    let runtime_manifest_features = cargo_feature_names("acacia-runtime");

    for feature in catalog_server_runtime_features() {
        assert!(
            runtime_manifest_features.contains(feature),
            "acacia-runtime must declare catalog server feature {feature}"
        );
    }
}

#[test]
fn catalog_import_features_are_declared_and_editor_app_forwarded() {
    let import_features = cargo_feature_names("acacia-import");
    let editor_app_features = cargo_feature_names("acacia-editor-app");

    for spec in catalog() {
        for import_feature in spec.import_features {
            assert!(
                import_features.contains(*import_feature),
                "acacia-import must declare catalog import feature {import_feature}"
            );
        }
        for editor_feature in spec.editor_app_features {
            assert!(
                editor_app_features.contains(*editor_feature),
                "acacia-editor-app must declare catalog editor feature {editor_feature}"
            );
            let entries = cargo_feature_entries("acacia-editor-app", editor_feature);
            for import_feature in spec.import_features {
                assert!(
                    entries
                        .iter()
                        .any(|entry| entry == &format!("acacia-import/{import_feature}")),
                    "acacia-editor-app feature {editor_feature} must forward import feature {import_feature}"
                );
            }
        }
    }
}

#[test]
fn catalog_editor_features_are_declared_across_editor_crates() {
    let manifests = [
        (
            "acacia-editor-manifest",
            CargoFeatureContext::EditorManifest,
            "acacia-editor-manifest",
        ),
        (
            "acacia-editor-cli",
            CargoFeatureContext::EditorCli,
            "acacia-editor-cli",
        ),
        (
            "acacia-play-child",
            CargoFeatureContext::PlayChild,
            "acacia-play-child",
        ),
        (
            "acacia-editor-app",
            CargoFeatureContext::EditorApp,
            "acacia-editor-app",
        ),
    ];

    for (crate_name, context, manifest) in manifests {
        let declared = cargo_feature_names(manifest);
        for feature in catalog_features(context) {
            assert!(
                declared.contains(feature),
                "{crate_name} must declare catalog editor feature {feature}"
            );
        }
    }
}

#[test]
fn editor_app_forwards_catalog_features_to_runtime_and_manifest() {
    for spec in catalog() {
        for shell_feature in spec.editor_app_features {
            let entries = cargo_feature_entries("acacia-editor-app", shell_feature);
            for expected in spec
                .runtime_features
                .iter()
                .map(|feature| format!("acacia-runtime/{feature}"))
                .chain(
                    spec.editor_manifest_features
                        .iter()
                        .map(|feature| format!("acacia-editor-manifest/{feature}")),
                )
            {
                assert!(
                    entries.iter().any(|entry| entry == &expected),
                    "acacia-editor-app feature {shell_feature} must include {expected}"
                );
            }
        }
    }
}

#[test]
fn import_features_follow_catalog_dependencies() {
    for spec in catalog() {
        for import_feature in spec.import_features {
            let entries = cargo_feature_entries("acacia-import", import_feature);
            for required in spec.requires {
                for required_feature in package_spec(required).unwrap().import_features {
                    assert!(
                        entries.iter().any(|entry| entry == required_feature),
                        "acacia-import feature {import_feature} must include required feature {required_feature}"
                    );
                }
            }
        }
    }
}

#[test]
fn runtime_features_follow_catalog_dependencies() {
    for spec in catalog() {
        for runtime_feature in spec.runtime_features {
            let entries = cargo_feature_entries("acacia-runtime", runtime_feature);
            for required in spec.requires {
                for required_feature in package_spec(required).unwrap().runtime_features {
                    assert!(
                        entries.iter().any(|entry| entry == required_feature),
                        "acacia-runtime feature {runtime_feature} must include required feature {required_feature}"
                    );
                }
            }
        }
    }
}

#[test]
fn editor_app_features_follow_catalog_dependencies() {
    for spec in catalog() {
        for editor_feature in spec.editor_app_features {
            let entries = cargo_feature_entries("acacia-editor-app", editor_feature);
            for required in spec.requires {
                for required_feature in package_spec(required).unwrap().editor_app_features {
                    assert!(
                        entries.iter().any(|entry| entry == required_feature),
                        "acacia-editor-app feature {editor_feature} must include required feature {required_feature}"
                    );
                }
            }
        }
    }
}

#[test]
fn play_child_features_forward_catalog_runtime_features() {
    let runtime_features = cargo_manifest("acacia-play-child").dependencies["acacia-runtime"]
        .features
        .clone();
    for spec in catalog() {
        for play_child_feature in spec.editor_runtime_features {
            let entries = cargo_feature_entries("acacia-play-child", play_child_feature);
            assert!(
                entries.iter().all(|entry| {
                    entry != "acacia-editor"
                        && entry != "dep:acacia-editor"
                        && !entry.starts_with("acacia-editor/")
                }),
                "acacia-play-child feature {play_child_feature} must not activate acacia-editor"
            );
            for manifest_feature in spec.editor_manifest_features {
                assert!(
                    entries.contains(&format!("acacia-editor-manifest?/{manifest_feature}")),
                    "acacia-play-child feature {play_child_feature} must weakly forward editor manifest feature {manifest_feature}"
                );
            }
            for runtime_feature in spec.runtime_features {
                assert!(
                    entries
                        .iter()
                        .any(|entry| entry == &format!("acacia-runtime?/{runtime_feature}"))
                        || runtime_features.iter().any(|feature| feature == runtime_feature),
                    "acacia-play-child feature {play_child_feature} must enable runtime feature {runtime_feature} through its edge or unconditional runtime dependency"
                );
            }
        }
    }
}

#[test]
fn generated_package_features_match_committed_cargo_manifests() {
    let manifests = [
        (
            CargoFeatureContext::Runtime,
            "acacia-runtime",
            "acacia-runtime",
        ),
        (
            CargoFeatureContext::Import,
            "acacia-import",
            "acacia-import",
        ),
        (
            CargoFeatureContext::EditorManifest,
            "acacia-editor-manifest",
            "acacia-editor-manifest",
        ),
        (
            CargoFeatureContext::EditorCli,
            "acacia-editor-cli",
            "acacia-editor-cli",
        ),
        (
            CargoFeatureContext::EditorApp,
            "acacia-editor-app",
            "acacia-editor-app",
        ),
    ];

    for (context, manifest, crate_name) in manifests {
        if let Some(default_features) = generated_default_cargo_features_for_context(context) {
            assert_eq!(
                cargo_feature_entries(manifest, "default"),
                default_features,
                "{crate_name} default feature must be generated from the package catalog"
            );
        }
        for generated in generated_cargo_features_for_context(context) {
            assert_eq!(
                cargo_feature_entries(manifest, &generated.name),
                generated.entries,
                "{crate_name} feature {} must be generated from the package catalog",
                generated.name
            );
        }
    }
}

#[test]
fn editor_hosts_forward_catalog_shader_features_to_editor_shaders() {
    let hosts = [
        ("acacia-editor-app", CargoFeatureContext::EditorApp, ""),
        ("acacia-editor-cli", CargoFeatureContext::EditorCli, ""),
        ("acacia-play-child", CargoFeatureContext::PlayChild, "?"),
    ];
    for (crate_name, context, marker) in hosts {
        for spec in catalog() {
            let entries = crate::generated_cargo_feature_entries_for_package(context, spec.id);
            for host_feature in crate::cargo_features_for_package(context, spec.id) {
                for shader_feature in crate::cargo_features_for_package(CargoFeatureContext::EditorShaders, spec.id) {
                    let expected = format!("acacia-editor-shaders{marker}/{shader_feature}");
                    assert!(
                        entries.iter().any(|entry| entry == &expected),
                        "{crate_name} feature {host_feature} must forward {expected}"
                    );
                }
            }
        }
    }
}

/// Every feature a dedicated server is built with, resolved by Cargo in one
/// graph: features only add up, so what the whole set leaves off no server of
/// fewer packages turns on. A `dependency/feature` entry without `?` also
/// turns on the feature named after an optional dependency, which in
/// acacia-runtime is a package's client feature.
#[test]
fn dedicated_server_features_turn_on_no_client_feature() {
    let mut server_features = catalog_server_runtime_features()
        .into_iter()
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    server_features.extend(
        cargo_feature_names("acacia-runtime")
            .into_iter()
            .filter(|feature| feature.starts_with("internal-server-")),
    );
    let client_features = catalog_runtime_features()
        .into_iter()
        .filter(|feature| !server_features.contains(*feature))
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    for feature in ["acacia-rendering", "acacia-rendering2d", "acacia-tilemap"] {
        assert!(client_features.contains(feature), "{feature} is a client feature");
    }

    server_features.insert("server".to_owned());
    let server = isolated_runtime_graph("server-features", &server_features.into_iter().collect::<Vec<_>>());

    let runtime = linked_features(&server, "acacia-runtime");
    assert!(runtime.contains("internal-server-tilemap"), "{runtime:?}");
    assert_eq!(
        runtime.intersection(&client_features).collect::<Vec<_>>(),
        Vec::<&String>::new(),
        "client features a dedicated server turns on"
    );
    for (package, data) in [
        ("acacia-tilemap", "tilemap2d"),
        ("acacia-render2d", "asset-data"),
        ("acacia-mesh", "asset-data"),
    ] {
        let features = linked_features(&server, package);
        assert!(
            features.contains(data) && !features.contains("render"),
            "a dedicated server takes only the data of {package}: {features:?}"
        );
    }
}
