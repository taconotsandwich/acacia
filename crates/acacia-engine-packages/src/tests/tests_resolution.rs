#[test]
fn project_resolution_includes_core_and_transitive_dependencies() {
    let resolved = resolve_engine_packages(["acacia-ui"]).unwrap();
    assert!(resolved.contains("acacia-core"));
    assert!(!resolved.contains("acacia-editor"));
    assert!(resolved.contains("acacia-ui"));
    assert!(resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-window"));
    assert!(!resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-rendering3d"));
}

#[test]
fn dedicated_server_runtime_features_are_explicit_and_headless() {
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-core"),
        &["acacia-core"]
    );
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-script-cs"),
        &["scripting"]
    );
    assert!(server_runtime_cargo_features_for_package("acacia-rendering2d").is_empty());
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-tilemap"),
        &["internal-server-tilemap"]
    );
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-terrain3d"),
        &["internal-server-terrain"]
    );
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-cloth"),
        &["internal-server-cloth"]
    );
    assert_eq!(
        runtime_cargo_features_for_package("acacia-http"),
        &["acacia-http"]
    );
    assert_eq!(
        server_runtime_cargo_features_for_package("acacia-http"),
        &["internal-server-http"]
    );
    for presentation in [
        "acacia-input",
        "acacia-rendering",
        "acacia-rendering2d",
        "acacia-lighting2d",
        "acacia-rendering3d",
        "acacia-ui",
        "acacia-audio",
        "acacia-video",
        "acacia-particles2d",
        "acacia-particles3d",
    ] {
        assert!(
            server_runtime_cargo_features_for_package(presentation).is_empty(),
            "{presentation} leaked into the dedicated server"
        );
    }
}

#[test]
fn navigation_runtime_features_select_only_their_own_dimension() {
    for (package, expected_dimension) in [
        ("acacia-navigation2d", "dimension-2d"),
        ("acacia-navigation3d", "dimension-3d"),
    ] {
        assert_eq!(runtime_cargo_features_for_package(package), [package]);
        assert_eq!(
            server_runtime_cargo_features_for_package(package),
            [package]
        );

        let dimensions = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, package)
            .into_iter()
            .filter(|entry| matches!(entry.as_str(), "dimension-2d" | "dimension-3d"))
            .collect::<Vec<_>>();
        assert_eq!(
            dimensions,
            [expected_dimension],
            "{package} must activate only {expected_dimension}"
        );
    }
}

#[test]
fn resolved_csharp_scripting_package_enables_server_scripting() {
    let packages = resolve_engine_packages(["acacia-script-cs"]).unwrap();
    let server_features = packages
        .enabled()
        .iter()
        .flat_map(|package| server_runtime_cargo_features_for_package(package))
        .copied()
        .collect::<BTreeSet<_>>();

    assert!(server_features.contains("scripting"));
}

#[test]
fn editor_build_resolution_does_not_inject_editor_host_package() {
    let resolved = resolve_editor_engine_packages(["acacia-ui"]).unwrap();
    assert!(resolved.contains("acacia-core"));
    assert!(!resolved.contains("acacia-editor"));
    assert!(resolved.contains("acacia-ui"));
    assert!(resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-window"));
    assert!(!resolved.contains("acacia-rendering2d"));
}

#[test]
fn rejects_unknown_package_ids() {
    let err = resolve_engine_packages(["does-not-exist"]).unwrap_err();
    assert_eq!(
        err,
        EnginePackageError::Unknown("does-not-exist".to_string())
    );
}

#[test]
fn rejects_duplicate_requested_packages() {
    let err = resolve_engine_packages(["acacia-ui", "acacia-ui"]).unwrap_err();
    assert_eq!(err, EnginePackageError::Duplicate("acacia-ui".to_string()));
}

#[test]
fn rejects_required_package_in_enabled_list() {
    let err = resolve_engine_packages(["acacia-core"]).unwrap_err();
    assert_eq!(
        err,
        EnginePackageError::RequiredListed("acacia-core".to_string())
    );
    assert!(resolve_engine_packages(["acacia-editor"])
        .unwrap()
        .contains("acacia-editor"));
}

#[test]
fn ui_is_general_and_does_not_require_2d_or_3d_rendering() {
    let spec = package_spec("acacia-ui").unwrap();
    assert_eq!(spec.requires, ["acacia-input", "acacia-window"]);
    assert!(!spec.requires.contains(&"acacia-rendering2d"));
    assert!(!spec.requires.contains(&"acacia-rendering3d"));
}

#[test]
fn window_package_owns_continuous_hosting_without_ui() {
    let resolved = resolve_engine_packages(["acacia-window"]).unwrap();
    assert!(resolved.contains("acacia-core"));
    assert!(!resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-window"));
    assert!(!resolved.contains("acacia-ui"));
    assert!(!resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-rendering3d"));

    let window = package_spec("acacia-window").unwrap();
    assert_eq!(
        window.crates,
        ["acacia-input-core", "acacia-window", "acacia-winit"]
    );
    assert_eq!(
        runtime_cargo_features_for_package("acacia-window"),
        ["acacia-window"]
    );
    let window_entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "acacia-window");
    assert!(window_entries.contains(&"internal-window".to_string()));
    assert!(window_entries.contains(&"acacia-script-cs?/acacia-window".to_string()));
    assert!(!window_entries.contains(&"acacia-ui".to_string()));

    let ui_entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "acacia-ui");
    assert!(ui_entries.contains(&"acacia-window".to_string()));
    assert!(!ui_entries.contains(&"internal-window".to_string()));

    let render = resolve_engine_packages(["acacia-rendering"]).unwrap();
    assert!(!render.contains("acacia-window"));
    let render_entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "acacia-rendering");
    assert!(!render_entries.contains(&"internal-window".to_string()));
    assert!(!render_entries.contains(&"acacia-window".to_string()));
}

#[test]
fn bundled_profiles_do_not_list_required_packages() {
    for profile in list_bundled_editor_build_profiles().unwrap() {
        assert!(!profile
            .packages
            .iter()
            .any(|id| id == REQUIRED_ENGINE_PACKAGE));
        resolve_bundled_editor_build_profile(&profile.id).unwrap();
    }
}

#[test]
fn tilemap_is_opt_in_and_depends_on_render2d() {
    let resolved = resolve_engine_packages(["acacia-rendering2d"]).unwrap();
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-tilemap"));
    assert!(!resolved.contains("acacia-lighting2d"));

    let shared_features = runtime_cargo_features_for_package("acacia-rendering");
    assert!(shared_features.contains(&"acacia-rendering"));
    let features = runtime_cargo_features_for_package("acacia-rendering2d");
    assert_eq!(features, ["acacia-rendering2d"]);

    let with_tilemap = resolve_engine_packages(["acacia-tilemap"]).unwrap();
    assert!(with_tilemap.contains("acacia-rendering"));
    assert!(with_tilemap.contains("acacia-rendering2d"));
    assert!(with_tilemap.contains("acacia-tilemap"));
    assert!(!with_tilemap.contains("acacia-animation2d"));
    assert_eq!(
        runtime_cargo_features_for_package("acacia-tilemap"),
        ["acacia-tilemap"]
    );
}

#[test]
fn light2d_package_is_opt_in_and_depends_on_render2d() {
    let resolved = resolve_engine_packages(["acacia-lighting2d"]).unwrap();
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-rendering2d"));
    assert!(resolved.contains("acacia-lighting2d"));
    assert_eq!(
        runtime_cargo_features_for_package("acacia-lighting2d"),
        ["acacia-lighting2d"]
    );
}

#[test]
fn render3d_package_depends_on_shared_rendering() {
    let resolved = resolve_engine_packages(["acacia-rendering3d"]).unwrap();
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-rendering3d"));
    assert!(runtime_cargo_features_for_package("acacia-rendering").contains(&"acacia-rendering"));
    assert!(
        runtime_cargo_features_for_package("acacia-rendering3d").contains(&"acacia-rendering3d")
    );

    let render3d = package_spec("acacia-rendering3d").unwrap();
    for tooling_crate in [
        "acacia-gltf",
        "acacia-fbx",
        "acacia-obj",
        "acacia-ufbx",
        "acacia-model-import",
        "acacia-animation3d",
    ] {
        assert!(!render3d.crates.contains(&tooling_crate));
    }
}

#[test]
fn model_format_importers_are_independent_tooling_packages() {
    for (package, owned_crate) in [
        ("acacia-import-gltf", "acacia-gltf"),
        ("acacia-import-fbx", "acacia-fbx"),
        ("acacia-import-obj", "acacia-obj"),
    ] {
        let spec = package_spec(package).unwrap();
        assert_eq!(spec.domain, EnginePackageDomain::Tooling);
        assert_eq!(spec.requires, ["acacia-rendering3d"]);
        assert_eq!(spec.crates, [owned_crate]);
        assert!(spec.runtime_features.is_empty());
        assert_eq!(spec.import_features, [package]);
        assert!(!spec.requires.contains(&"acacia-animation3d"));
    }
}

#[test]
fn editor_cargo_features_follow_resolved_package_set() {
    let resolved = resolve_editor_engine_packages(["acacia-ui", "acacia-rendering2d"]).unwrap();
    let features = editor_cargo_features_for_packages(&resolved);

    assert!(features.contains(&"editor-package-acacia-input".to_string()));
    assert!(features.contains(&"editor-package-acacia-rendering".to_string()));
    assert!(features.contains(&"editor-package-acacia-rendering2d".to_string()));
    assert!(features.contains(&"editor-package-acacia-window".to_string()));
    assert!(features.contains(&"editor-package-acacia-ui".to_string()));
    assert!(!features.contains(&"editor-package-acacia-rendering3d".to_string()));
    assert!(!features.contains(&"editor-package-acacia-audio".to_string()));
}

#[test]
fn ui_package_stays_render_dimension_neutral_for_editor_builds() {
    let resolved = resolve_editor_engine_packages(["acacia-ui"]).unwrap();
    let features = editor_cargo_features_for_packages(&resolved);

    assert!(resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(resolved.contains("acacia-window"));
    assert!(resolved.contains("acacia-ui"));
    assert!(!resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-rendering3d"));
    assert!(features.contains(&"editor-package-acacia-input".to_string()));
    assert!(features.contains(&"editor-package-acacia-rendering".to_string()));
    assert!(features.contains(&"editor-package-acacia-window".to_string()));
    assert!(features.contains(&"editor-package-acacia-ui".to_string()));
    assert!(!features.contains(&"editor-package-acacia-rendering2d".to_string()));
    assert!(!features.contains(&"editor-package-acacia-rendering3d".to_string()));
}

#[test]
fn catalog_runtime_features_are_declared_and_forwarded_to_scripting() {
    let runtime_manifest_features = cargo_feature_names(ACACIA_RUNTIME_CARGO_TOML);
    let scripting_features = cargo_feature_names(ACACIA_SCRIPTING_CARGO_TOML);
    let scripting_ffi_features = cargo_feature_names(ACACIA_SCRIPTING_FFI_CARGO_TOML);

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
        assert!(
            scripting_ffi_features.contains(feature),
            "acacia-scripting-ffi must declare catalog runtime feature {feature}"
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
        assert!(
            scripting_entries
                .iter()
                .any(|entry| entry == &format!("acacia-scripting-ffi/{feature}")),
            "acacia-script-cs feature {feature} must forward to acacia-scripting-ffi"
        );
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
fn catalog_import_features_are_declared_and_editor_forwarded() {
    let import_features = cargo_feature_names(ACACIA_IMPORT_CARGO_TOML);
    let editor_features = cargo_feature_names(ACACIA_EDITOR_CARGO_TOML);

    for spec in catalog() {
        for import_feature in spec.import_features {
            assert!(
                import_features.contains(*import_feature),
                "acacia-import must declare catalog import feature {import_feature}"
            );
        }
        for editor_feature in spec.editor_features {
            assert!(
                editor_features.contains(*editor_feature),
                "acacia-editor must declare catalog editor feature {editor_feature}"
            );
            let entries = cargo_feature_entries(ACACIA_EDITOR_CARGO_TOML, editor_feature);
            for import_feature in spec.import_features {
                assert!(
                    entries
                        .iter()
                        .any(|entry| entry == &format!("acacia-import/{import_feature}")),
                    "acacia-editor feature {editor_feature} must forward import feature {import_feature}"
                );
            }
        }
    }
}

#[test]
fn catalog_editor_features_are_declared_across_editor_crates() {
    let manifests = [
        (
            "acacia-editor",
            CargoFeatureContext::Editor,
            ACACIA_EDITOR_CARGO_TOML,
        ),
        (
            "acacia-editor-manifest",
            CargoFeatureContext::EditorManifest,
            ACACIA_EDITOR_MANIFEST_CARGO_TOML,
        ),
        (
            "acacia-editor-runtime",
            CargoFeatureContext::EditorRuntime,
            ACACIA_EDITOR_RUNTIME_CARGO_TOML,
        ),
        (
            "acacia-editor-shell",
            CargoFeatureContext::EditorShell,
            ACACIA_EDITOR_SHELL_CARGO_TOML,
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
fn editor_shell_forwards_catalog_editor_features_to_runtime_manifest_and_core() {
    for spec in catalog() {
        for shell_feature in spec.editor_shell_features {
            let entries = cargo_feature_entries(ACACIA_EDITOR_SHELL_CARGO_TOML, shell_feature);
            for expected in spec
                .editor_features
                .iter()
                .map(|feature| {
                    if spec.id == "acacia-editor" {
                        "dep:acacia-editor".to_string()
                    } else {
                        format!("acacia-editor?/{feature}")
                    }
                })
                .chain(
                    spec.editor_manifest_features
                        .iter()
                        .map(|feature| format!("acacia-editor-manifest/{feature}")),
                )
                .chain(
                    spec.editor_runtime_features
                        .iter()
                        .map(|feature| format!("acacia-editor-runtime/{feature}")),
                )
            {
                assert!(
                    entries.iter().any(|entry| entry == &expected),
                    "acacia-editor-shell feature {shell_feature} must include {expected}"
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
fn editor_shell_features_follow_catalog_dependencies() {
    for spec in catalog() {
        for editor_feature in spec.editor_shell_features {
            let entries = cargo_feature_entries(ACACIA_EDITOR_SHELL_CARGO_TOML, editor_feature);
            for required in spec.requires {
                for required_feature in package_spec(required).unwrap().editor_shell_features {
                    assert!(
                        entries.iter().any(|entry| entry == required_feature),
                        "acacia-editor-shell feature {editor_feature} must include required feature {required_feature}"
                    );
                }
            }
        }
    }
}

#[test]
fn editor_runtime_features_forward_catalog_runtime_features() {
    for spec in catalog() {
        for editor_feature in spec.editor_runtime_features {
            let entries = cargo_feature_entries(ACACIA_EDITOR_RUNTIME_CARGO_TOML, editor_feature);
            assert!(
                entries.iter().all(|entry| {
                    entry != "acacia-editor"
                        && entry != "dep:acacia-editor"
                        && !entry.starts_with("acacia-editor/")
                }),
                "acacia-editor-runtime feature {editor_feature} must not activate acacia-editor"
            );
            for forwarded_feature in spec.editor_features {
                assert!(
                    entries.contains(&format!("acacia-editor?/{forwarded_feature}")),
                    "acacia-editor-runtime feature {editor_feature} must weakly forward editor feature {forwarded_feature}"
                );
            }
            for runtime_feature in spec.runtime_features {
                assert!(
                    entries
                        .iter()
                        .any(|entry| entry == &format!("acacia-runtime/{runtime_feature}")),
                    "acacia-editor-runtime feature {editor_feature} must forward runtime feature {runtime_feature}"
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
            CargoFeatureContext::ScriptingFfi,
            ACACIA_SCRIPTING_FFI_CARGO_TOML,
            "acacia-scripting-ffi",
        ),
        (
            CargoFeatureContext::Editor,
            ACACIA_EDITOR_CARGO_TOML,
            "acacia-editor",
        ),
        (
            CargoFeatureContext::EditorManifest,
            ACACIA_EDITOR_MANIFEST_CARGO_TOML,
            "acacia-editor-manifest",
        ),
        (
            CargoFeatureContext::EditorRuntime,
            ACACIA_EDITOR_RUNTIME_CARGO_TOML,
            "acacia-editor-runtime",
        ),
        (
            CargoFeatureContext::EditorShell,
            ACACIA_EDITOR_SHELL_CARGO_TOML,
            "acacia-editor-shell",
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
