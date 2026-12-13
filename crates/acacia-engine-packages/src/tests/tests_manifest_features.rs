#[test]
fn catalog_runtime_features_are_declared_and_forwarded_to_scripting() {
    let runtime_manifest_features = cargo_feature_names(ACACIA_RUNTIME_CARGO_TOML);
    let scripting_features = cargo_feature_names(ACACIA_SCRIPTING_CARGO_TOML);

    for feature in catalog_runtime_features() {
        // `scripting` (C#) and `scripting-rs` (native Rust) are the two scripting
        // *host enabler* features: each activates its own optional host dependency
        // (`acacia-script-cs` with `dotnet`, `acacia-script-rs`) rather than
        // weak-forwarding a per-domain feature into an already-present C# host.
        // Both are exempt from the forward-shape assertions that every C# *domain*
        // feature must satisfy.
        if feature == "scripting" || feature == "scripting-rs" {
            assert!(
                runtime_manifest_features.contains(feature),
                "acacia-runtime must declare the {feature} host feature"
            );
            continue;
        }
        assert!(
            runtime_manifest_features.contains(feature),
            "acacia-runtime must declare catalog runtime feature {feature}"
        );
        assert!(
            scripting_features.contains(feature),
            "acacia-script-cs must declare catalog runtime feature {feature}"
        );

        // Domain features weak-forward into acacia-script-cs so the C# host is
        // only touched when it is already enabled; stripping the host (opting
        // the acacia-script-cs package out) then leaves these forwards dormant.
        let runtime_entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, feature);
        assert!(
            runtime_entries
                .iter()
                .any(|entry| entry == &format!("acacia-script-cs?/{feature}")),
            "acacia-runtime feature {feature} must weakly forward to acacia-script-cs"
        );

        let scripting_entries = cargo_feature_entries(ACACIA_SCRIPTING_CARGO_TOML, feature);
        let spec = catalog().iter().find(|spec| spec.scripting_features.contains(&feature))
            .expect("a scripting feature belongs to a catalog package");
        // Every scripting build links the scripting FFI itself; a package's
        // own FFI crates are linked by its scripting feature.
        for ffi_crate in spec
            .crates
            .iter()
            .filter(|name| name.ends_with("-ffi") && **name != "acacia-scripting-ffi")
        {
            let entry = format!("dep:{ffi_crate}");
            assert!(
                spec.scripting_feature_entries.iter().any(|actual| *actual == entry),
                "acacia-script-cs feature {feature} must link its package's {ffi_crate}"
            );
        }
        for entry in spec.scripting_feature_entries {
            assert!(
                scripting_entries.iter().any(|actual| actual == entry),
                "acacia-script-cs feature {feature} must link its catalog provider {entry}"
            );
        }
    }
}

#[test]
fn catalog_server_runtime_features_are_declared_by_the_runtime() {
    let runtime_manifest_features = cargo_feature_names(ACACIA_RUNTIME_CARGO_TOML);

    for feature in catalog_server_runtime_features() {
        assert!(
            runtime_manifest_features.contains(feature),
            "acacia-runtime must declare catalog server feature {feature}"
        );
    }
}

#[test]
fn catalog_import_features_are_declared_and_editor_app_forwarded() {
    let import_features = cargo_feature_names(ACACIA_IMPORT_CARGO_TOML);
    let editor_app_features = cargo_feature_names(ACACIA_EDITOR_APP_CARGO_TOML);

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
            let entries = cargo_feature_entries(ACACIA_EDITOR_APP_CARGO_TOML, editor_feature);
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
            ACACIA_EDITOR_MANIFEST_CARGO_TOML,
        ),
        (
            "acacia-editor-cli",
            CargoFeatureContext::EditorCli,
            ACACIA_EDITOR_CLI_CARGO_TOML,
        ),
        (
            "acacia-play-child",
            CargoFeatureContext::PlayChild,
            ACACIA_PLAY_CHILD_CARGO_TOML,
        ),
        (
            "acacia-editor-app",
            CargoFeatureContext::EditorApp,
            ACACIA_EDITOR_APP_CARGO_TOML,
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
            let entries = cargo_feature_entries(ACACIA_EDITOR_APP_CARGO_TOML, shell_feature);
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
            let entries = cargo_feature_entries(ACACIA_IMPORT_CARGO_TOML, import_feature);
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
            let entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, runtime_feature);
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
            let entries = cargo_feature_entries(ACACIA_EDITOR_APP_CARGO_TOML, editor_feature);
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
    let manifest = toml::from_str::<toml::Value>(ACACIA_PLAY_CHILD_CARGO_TOML).unwrap();
    let runtime_features = manifest["dependencies"]["acacia-runtime"]
        .get("features")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    for spec in catalog() {
        for play_child_feature in spec.editor_runtime_features {
            let entries = cargo_feature_entries(ACACIA_PLAY_CHILD_CARGO_TOML, play_child_feature);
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
                        || runtime_features.iter().any(|feature| feature.as_str() == Some(runtime_feature)),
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
            ACACIA_RUNTIME_CARGO_TOML,
            "acacia-runtime",
        ),
        (
            CargoFeatureContext::Import,
            ACACIA_IMPORT_CARGO_TOML,
            "acacia-import",
        ),
        (
            CargoFeatureContext::Scripting,
            ACACIA_SCRIPTING_CARGO_TOML,
            "acacia-script-cs",
        ),
        (
            CargoFeatureContext::EditorManifest,
            ACACIA_EDITOR_MANIFEST_CARGO_TOML,
            "acacia-editor-manifest",
        ),
        (
            CargoFeatureContext::EditorCli,
            ACACIA_EDITOR_CLI_CARGO_TOML,
            "acacia-editor-cli",
        ),
        (
            CargoFeatureContext::EditorApp,
            ACACIA_EDITOR_APP_CARGO_TOML,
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
        ("acacia-editor-app", CargoFeatureContext::EditorApp, ACACIA_EDITOR_APP_CARGO_TOML, ""),
        ("acacia-editor-cli", CargoFeatureContext::EditorCli, ACACIA_EDITOR_CLI_CARGO_TOML, ""),
        ("acacia-play-child", CargoFeatureContext::PlayChild, ACACIA_PLAY_CHILD_CARGO_TOML, "?"),
    ];
    for (crate_name, context, manifest, marker) in hosts {
        for spec in catalog() {
            for host_feature in crate::cargo_features_for_package(context, spec.id) {
                let entries = cargo_feature_entries(manifest, host_feature);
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
