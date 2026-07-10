pub mod feature_sync;

mod catalog;
mod editor_build_plan;
mod features;
mod managed;
mod manifest;
mod platform;
mod profiles;
mod resolution;

pub use catalog::{
    catalog, catalog_hash, package_spec, BundleArtifact, EnginePackageDomain, EnginePackageKind,
    EnginePackageSpec,
};
pub use editor_build_plan::{resolve_editor_build_plan, EditorBuildPlan};
pub use features::{
    bundle_artifacts_for_packages, cargo_feature_entries_for_package, cargo_features_for_package,
    cargo_features_for_packages, editor_cargo_features_for_package,
    editor_cargo_features_for_packages, generated_cargo_feature_entries_for_package,
    generated_cargo_features_for_context, generated_default_cargo_features_for_context,
    runtime_cargo_features_for_package, server_runtime_cargo_features_for_package,
    CargoFeatureContext, GeneratedCargoFeature,
};
pub use managed::{managed_engine_package_define, managed_engine_package_defines};
pub use manifest::{
    editor_package_manifest_candidates_from_executable, EditorPackageBuildManifest,
    EDITOR_BUILD_MANIFEST_FILE, EDITOR_BUILD_MANIFEST_SCHEMA,
};
pub use platform::{
    enabled_platform_build_targets, host_platform_package_id, platform_build_target,
    platform_build_targets, PlatformBuildTargetSpec, PLATFORM_BUILD_PACKAGE,
    PLATFORM_BUILD_TARGETS,
};
pub use profiles::{
    bundled_template_presets, default_template_id, editor_build_profile_root,
    list_bundled_editor_build_profiles, list_editor_build_profiles,
    load_bundled_editor_build_profile, load_editor_build_profile, load_named_editor_build_profile,
    resolve_bundled_editor_build_profile, resolve_custom_editor_build_packages,
    resolve_editor_build_profile, resolve_loaded_editor_build_profile, template_project_packages,
    EditorBuildProfile, EditorBuildProfileError, EditorBuildProfileTemplate,
    ResolvedEditorBuildProfile, TemplatePreset, EDITOR_BUILD_PROFILE_DIR,
    EDITOR_BUILD_PROFILE_SCHEMA,
};
pub use resolution::{
    resolve_editor_engine_packages, resolve_engine_packages, resolve_engine_packages_for_context,
    EnginePackageError, PackageResolutionContext, ResolvedEnginePackages, EDITOR_CORE_PACKAGE,
    REQUIRED_ENGINE_PACKAGE,
};

#[cfg(test)]
mod tests {
    use std::{
        collections::BTreeSet,
        path::{Path, PathBuf},
    };

    use super::*;

    const ACACIA_EDITOR_CARGO_TOML: &str = include_str!("../../acacia-editor/Cargo.toml");
    const ACACIA_EDITOR_MANIFEST_CARGO_TOML: &str =
        include_str!("../../acacia-editor-manifest/Cargo.toml");
    const ACACIA_EDITOR_RUNTIME_CARGO_TOML: &str =
        include_str!("../../acacia-editor-runtime/Cargo.toml");
    const ACACIA_EDITOR_SHELL_CARGO_TOML: &str =
        include_str!("../../acacia-editor-shell/Cargo.toml");
    const ACACIA_IMPORT_CARGO_TOML: &str = include_str!("../../acacia-import/Cargo.toml");
    const ACACIA_RUNTIME_CARGO_TOML: &str = include_str!("../../acacia-runtime/Cargo.toml");
    const ACACIA_SCRIPTING_CARGO_TOML: &str = include_str!("../../acacia-scripting/Cargo.toml");
    const ACACIA_SCRIPTING_FFI_CARGO_TOML: &str =
        include_str!("../../acacia-scripting-ffi/Cargo.toml");

    fn cargo_feature_names(manifest: &str) -> BTreeSet<String> {
        let manifest = manifest.parse::<toml::Value>().unwrap();
        manifest
            .get("features")
            .and_then(toml::Value::as_table)
            .unwrap()
            .keys()
            .cloned()
            .collect()
    }

    fn cargo_feature_entries(manifest: &str, feature: &str) -> Vec<String> {
        let manifest = manifest.parse::<toml::Value>().unwrap();
        manifest
            .get("features")
            .and_then(toml::Value::as_table)
            .and_then(|features| features.get(feature))
            .and_then(toml::Value::as_array)
            .unwrap_or_else(|| panic!("missing feature {feature}"))
            .iter()
            .map(|entry| {
                entry
                    .as_str()
                    .unwrap_or_else(|| panic!("feature {feature} contains non-string entry"))
                    .to_string()
            })
            .collect()
    }

    fn catalog_runtime_features() -> BTreeSet<&'static str> {
        catalog()
            .iter()
            .flat_map(|spec| spec.runtime_features.iter().copied())
            .collect()
    }

    fn catalog_server_runtime_features() -> BTreeSet<&'static str> {
        catalog()
            .iter()
            .flat_map(|spec| spec.server_runtime_features.iter().copied())
            .collect()
    }

    fn catalog_features(context: CargoFeatureContext) -> BTreeSet<&'static str> {
        catalog()
            .iter()
            .flat_map(|spec| cargo_features_for_package(context, spec.id).iter().copied())
            .collect()
    }

    #[test]
    fn project_resolution_includes_core_and_transitive_dependencies() {
        let resolved = resolve_engine_packages(["acacia-ui"]).unwrap();
        assert!(resolved.contains("acacia-core"));
        assert!(!resolved.contains("acacia-editor"));
        assert!(resolved.contains("acacia-ui"));
        assert!(resolved.contains("acacia-input"));
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-window"));
        assert!(!resolved.contains("acacia-render2d"));
        assert!(!resolved.contains("acacia-render3d"));
    }

    #[test]
    fn dedicated_server_runtime_features_are_explicit_and_headless() {
        assert_eq!(
            server_runtime_cargo_features_for_package("acacia-core"),
            &["acacia-core"]
        );
        assert_eq!(
            server_runtime_cargo_features_for_package("acacia-render2d"),
            &["internal-server-tilemap"]
        );
        assert_eq!(
            server_runtime_cargo_features_for_package("acacia-terrain"),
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
            "acacia-render",
            "acacia-light2d",
            "acacia-render3d",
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
    fn editor_build_resolution_does_not_inject_editor_host_package() {
        let resolved = resolve_editor_engine_packages(["acacia-ui"]).unwrap();
        assert!(resolved.contains("acacia-core"));
        assert!(!resolved.contains("acacia-editor"));
        assert!(resolved.contains("acacia-ui"));
        assert!(resolved.contains("acacia-input"));
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-window"));
        assert!(!resolved.contains("acacia-render2d"));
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
        assert_eq!(spec.requires, ["acacia-window"]);
        assert!(!spec.requires.contains(&"acacia-render2d"));
        assert!(!spec.requires.contains(&"acacia-render3d"));
    }

    #[test]
    fn window_package_owns_continuous_hosting_without_ui() {
        let resolved = resolve_engine_packages(["acacia-window"]).unwrap();
        assert!(resolved.contains("acacia-core"));
        assert!(resolved.contains("acacia-input"));
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-window"));
        assert!(!resolved.contains("acacia-ui"));
        assert!(!resolved.contains("acacia-render2d"));
        assert!(!resolved.contains("acacia-render3d"));

        let window = package_spec("acacia-window").unwrap();
        assert_eq!(window.crates, ["acacia-window", "acacia-winit"]);
        assert_eq!(
            runtime_cargo_features_for_package("acacia-window"),
            ["acacia-window"]
        );
        let window_entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "acacia-window");
        assert!(window_entries.contains(&"internal-window".to_string()));
        assert!(window_entries.contains(&"acacia-scripting/acacia-window".to_string()));
        assert!(!window_entries.contains(&"acacia-ui".to_string()));

        let ui_entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "acacia-ui");
        assert!(ui_entries.contains(&"acacia-window".to_string()));
        assert!(!ui_entries.contains(&"internal-window".to_string()));

        let render = resolve_engine_packages(["acacia-render"]).unwrap();
        assert!(!render.contains("acacia-window"));
        let render_entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, "acacia-render");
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
    fn render2d_package_owns_tilemap_but_not_lighting_runtime() {
        let resolved = resolve_engine_packages(["acacia-render2d"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render2d"));
        assert!(!resolved.contains("acacia-light2d"));

        let shared_features = runtime_cargo_features_for_package("acacia-render");
        assert!(shared_features.contains(&"acacia-render"));
        let features = runtime_cargo_features_for_package("acacia-render2d");
        assert_eq!(features, ["acacia-render2d"]);
    }

    #[test]
    fn light2d_package_is_opt_in_and_depends_on_render2d() {
        let resolved = resolve_engine_packages(["acacia-light2d"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render2d"));
        assert!(resolved.contains("acacia-light2d"));
        assert_eq!(
            runtime_cargo_features_for_package("acacia-light2d"),
            ["acacia-light2d"]
        );
    }

    #[test]
    fn render3d_package_depends_on_shared_rendering() {
        let resolved = resolve_engine_packages(["acacia-render3d"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render3d"));
        assert!(runtime_cargo_features_for_package("acacia-render").contains(&"acacia-render"));
        assert!(runtime_cargo_features_for_package("acacia-render3d").contains(&"acacia-render3d"));

        let render3d = package_spec("acacia-render3d").unwrap();
        for tooling_crate in [
            "acacia-gltf",
            "acacia-fbx",
            "acacia-obj",
            "acacia-ufbx",
            "acacia-model-import",
            "acacia-animation",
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
            assert_eq!(spec.requires, ["acacia-render3d"]);
            assert_eq!(spec.crates, [owned_crate]);
            assert!(spec.runtime_features.is_empty());
            assert_eq!(spec.import_features, [package]);
            assert!(!spec.requires.contains(&"acacia-animation"));
        }
    }

    #[test]
    fn editor_cargo_features_follow_resolved_package_set() {
        let resolved = resolve_editor_engine_packages(["acacia-ui", "acacia-render2d"]).unwrap();
        let features = editor_cargo_features_for_packages(&resolved);

        assert!(features.contains(&"editor-package-acacia-input".to_string()));
        assert!(features.contains(&"editor-package-acacia-render".to_string()));
        assert!(features.contains(&"editor-package-acacia-render2d".to_string()));
        assert!(features.contains(&"editor-package-acacia-window".to_string()));
        assert!(features.contains(&"editor-package-acacia-ui".to_string()));
        assert!(!features.contains(&"editor-package-acacia-render3d".to_string()));
        assert!(!features.contains(&"editor-package-acacia-audio".to_string()));
    }

    #[test]
    fn ui_package_stays_render_dimension_neutral_for_editor_builds() {
        let resolved = resolve_editor_engine_packages(["acacia-ui"]).unwrap();
        let features = editor_cargo_features_for_packages(&resolved);

        assert!(resolved.contains("acacia-input"));
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-window"));
        assert!(resolved.contains("acacia-ui"));
        assert!(!resolved.contains("acacia-render2d"));
        assert!(!resolved.contains("acacia-render3d"));
        assert!(features.contains(&"editor-package-acacia-input".to_string()));
        assert!(features.contains(&"editor-package-acacia-render".to_string()));
        assert!(features.contains(&"editor-package-acacia-window".to_string()));
        assert!(features.contains(&"editor-package-acacia-ui".to_string()));
        assert!(!features.contains(&"editor-package-acacia-render2d".to_string()));
        assert!(!features.contains(&"editor-package-acacia-render3d".to_string()));
    }

    #[test]
    fn catalog_runtime_features_are_declared_and_forwarded_to_scripting() {
        let runtime_manifest_features = cargo_feature_names(ACACIA_RUNTIME_CARGO_TOML);
        let scripting_features = cargo_feature_names(ACACIA_SCRIPTING_CARGO_TOML);
        let scripting_ffi_features = cargo_feature_names(ACACIA_SCRIPTING_FFI_CARGO_TOML);

        for feature in catalog_runtime_features() {
            assert!(
                runtime_manifest_features.contains(feature),
                "acacia-runtime must declare catalog runtime feature {feature}"
            );
            assert!(
                scripting_features.contains(feature),
                "acacia-scripting must declare catalog runtime feature {feature}"
            );
            assert!(
                scripting_ffi_features.contains(feature),
                "acacia-scripting-ffi must declare catalog runtime feature {feature}"
            );

            let runtime_entries = cargo_feature_entries(ACACIA_RUNTIME_CARGO_TOML, feature);
            assert!(
                runtime_entries
                    .iter()
                    .any(|entry| entry == &format!("acacia-scripting/{feature}")),
                "acacia-runtime feature {feature} must forward to acacia-scripting"
            );

            let scripting_entries = cargo_feature_entries(ACACIA_SCRIPTING_CARGO_TOML, feature);
            assert!(
                scripting_entries
                    .iter()
                    .any(|entry| entry == &format!("acacia-scripting-ffi/{feature}")),
                "acacia-scripting feature {feature} must forward to acacia-scripting-ffi"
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
                let entries =
                    cargo_feature_entries(ACACIA_EDITOR_RUNTIME_CARGO_TOML, editor_feature);
                assert!(
                    entries.iter().all(|entry| {
                        entry != "dep:acacia-editor"
                            && !entry.starts_with("acacia-editor/")
                            && !entry.starts_with("acacia-editor?/")
                    }),
                    "acacia-editor-runtime feature {editor_feature} must not forward to acacia-editor"
                );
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
                "acacia-scripting",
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

    #[test]
    fn terrain_is_its_own_3d_render_package() {
        let resolved = resolve_engine_packages(["acacia-terrain"]).unwrap();
        assert!(resolved.contains("acacia-render"));
        assert!(resolved.contains("acacia-render3d"));
        assert!(resolved.contains("acacia-terrain"));
        let features = runtime_cargo_features_for_package("acacia-terrain");
        assert_eq!(features, ["acacia-terrain"]);
    }

    #[test]
    fn cloth_is_its_own_3d_package() {
        let resolved = resolve_engine_packages(["acacia-cloth"]).unwrap();
        assert!(resolved.contains("acacia-render3d"));
        assert!(resolved.contains("acacia-physics3d"));
        assert!(resolved.contains("acacia-cloth"));
        assert!(runtime_cargo_features_for_package("acacia-cloth").contains(&"acacia-cloth"));
    }

    #[test]
    fn behavior_and_collections_are_explicit_feature_packages() {
        let resolved = resolve_engine_packages(["acacia-behavior", "acacia-collections"]).unwrap();
        assert!(resolved.contains("acacia-behavior"));
        assert!(resolved.contains("acacia-collections"));
        assert!(runtime_cargo_features_for_package("acacia-behavior").contains(&"acacia-behavior"));
        assert!(runtime_cargo_features_for_package("acacia-collections")
            .contains(&"acacia-collections"));
    }

    #[test]
    fn timeline_includes_audio_track_dependency() {
        let resolved = resolve_engine_packages(["acacia-timeline"]).unwrap();
        assert!(resolved.contains("acacia-animation"));
        assert!(resolved.contains("acacia-audio"));
        assert!(resolved.contains("acacia-timeline"));
    }

    #[test]
    fn platform_build_package_registers_no_target_by_itself() {
        let resolved = resolve_engine_packages([PLATFORM_BUILD_PACKAGE]).unwrap();
        assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
        assert!(enabled_platform_build_targets(&resolved).is_empty());
    }

    #[test]
    fn platform_targets_are_package_filtered() {
        let resolved = resolve_engine_packages(["acacia-platform-macos"]).unwrap();
        let targets = enabled_platform_build_targets(&resolved);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].token, "macos");
        assert_eq!(targets[0].package_id, "acacia-platform-macos");
        assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
        assert!(!targets.iter().any(|target| target.token == "linux"));
    }

    #[test]
    fn managed_defines_cover_transitive_enabled_packages() {
        let resolved = resolve_engine_packages(["acacia-ui", "acacia-render2d"]).unwrap();
        let defines = managed_engine_package_defines(&resolved);
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_CORE"));
        assert!(!defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_EDITOR"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_INPUT"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_RENDER2D"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
        assert_eq!(
            managed_engine_package_define("acacia-particles2d"),
            "ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D"
        );
    }

    #[test]
    fn http_package_has_one_managed_surface_and_a_server_only_native_slice() {
        let resolved = resolve_engine_packages(["acacia-http"]).unwrap();
        let defines = managed_engine_package_defines(&resolved);

        assert!(resolved.contains("acacia-core"));
        assert!(resolved.contains("acacia-http"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_HTTP"));
        assert_eq!(
            runtime_cargo_features_for_package("acacia-http"),
            &["acacia-http"]
        );
        assert_eq!(
            server_runtime_cargo_features_for_package("acacia-http"),
            &["internal-server-http"]
        );
    }

    #[test]
    fn editor_build_managed_defines_include_explicit_editor_host_package() {
        let resolved = resolve_editor_engine_packages(["acacia-editor", "acacia-ui"]).unwrap();
        let defines = managed_engine_package_defines(&resolved);

        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_EDITOR"));
        assert!(defines.contains("ACACIA_ENGINE_PACKAGE_ACACIA_UI"));
    }

    #[test]
    fn editor_profile_tomls_resolve_through_catalog() {
        let root = editor_build_profile_root(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .as_path(),
        );
        let profiles = list_editor_build_profiles(&root).unwrap();
        let ids = profiles
            .iter()
            .map(|profile| profile.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(ids, ["2d", "3d", "core", "editor-core", "full", "headless"]);

        let core = resolve_editor_build_profile(&root, "core").unwrap();
        assert!(core.packages.requested().is_empty());
        assert!(core.packages.contains(REQUIRED_ENGINE_PACKAGE));
        assert!(!core.packages.contains(EDITOR_CORE_PACKAGE));
        assert!(!core.packages.contains("acacia-input"));
        assert!(!core.packages.contains("acacia-render"));
        assert!(!core.packages.contains("acacia-window"));
        assert!(!core.packages.contains("acacia-storage"));
        assert!(!core.packages.contains("acacia-ui"));
        assert!(!core.packages.contains("acacia-render2d"));
        assert!(!core.packages.contains("acacia-render3d"));

        // `headless` is `full` minus the editor: every optional non-editor
        // package resolves, but never `acacia-editor`, so the bundle carries the
        // CLI + managed engine with no editor/launcher artifacts.
        let headless = resolve_editor_build_profile(&root, "headless").unwrap();
        assert!(headless.packages.contains(REQUIRED_ENGINE_PACKAGE));
        assert!(headless.packages.contains("acacia-render"));
        assert!(headless.packages.contains("acacia-window"));
        assert!(!headless.packages.contains(EDITOR_CORE_PACKAGE));

        let editor_core = resolve_editor_build_profile(&root, "editor-core").unwrap();
        assert_eq!(
            editor_core.packages.requested(),
            &[EDITOR_CORE_PACKAGE.to_string()]
        );
        assert!(editor_core.packages.contains(REQUIRED_ENGINE_PACKAGE));
        assert!(editor_core.packages.contains(EDITOR_CORE_PACKAGE));
        assert!(!editor_core.packages.contains("acacia-render"));

        let two_d = resolve_editor_build_profile(&root, "2d").unwrap();
        assert!(two_d.packages.contains(EDITOR_CORE_PACKAGE));
        assert!(two_d.packages.contains("acacia-render2d"));
        assert!(two_d.packages.contains("acacia-render"));
        assert!(!two_d.packages.contains("acacia-render3d"));

        let three_d = resolve_editor_build_profile(&root, "3d").unwrap();
        assert!(three_d.packages.contains(EDITOR_CORE_PACKAGE));
        assert!(three_d.packages.contains("acacia-render3d"));
        assert!(three_d.packages.contains("acacia-import-gltf"));
        assert!(!three_d.packages.contains("acacia-import-fbx"));
        assert!(!three_d.packages.contains("acacia-import-obj"));
        assert!(three_d.packages.contains("acacia-terrain"));
        assert!(!three_d.packages.contains("acacia-render2d"));
    }

    #[test]
    fn editor_profile_artifacts_follow_resolved_packages() {
        let root = editor_build_profile_root(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .as_path(),
        );

        let core = resolve_editor_build_profile(&root, "core").unwrap();
        let core_artifacts = bundle_artifacts_for_packages(&core.packages);
        assert_eq!(
            core_artifacts,
            vec![BundleArtifact::Cli, BundleArtifact::ManagedEngine]
        );

        // The named `headless` profile enables the full non-editor package set
        // yet still yields only the CLI + managed-engine artifacts: no editor
        // package means no editor/launcher artifacts, deterministically.
        let headless = resolve_editor_build_profile(&root, "headless").unwrap();
        let headless_artifacts = bundle_artifacts_for_packages(&headless.packages);
        assert_eq!(
            headless_artifacts,
            vec![BundleArtifact::Cli, BundleArtifact::ManagedEngine]
        );

        let editor_core = resolve_editor_build_profile(&root, "editor-core").unwrap();
        let editor_core_artifacts = bundle_artifacts_for_packages(&editor_core.packages);
        assert!(editor_core_artifacts.contains(&BundleArtifact::Cli));
        assert!(editor_core_artifacts.contains(&BundleArtifact::ManagedEngine));
        assert!(editor_core_artifacts.contains(&BundleArtifact::ManagedEditor));
        assert!(editor_core_artifacts.contains(&BundleArtifact::EditorShell));
        assert!(editor_core_artifacts.contains(&BundleArtifact::Launcher));

        let two_d = resolve_editor_build_profile(&root, "2d").unwrap();
        let two_d_artifacts = bundle_artifacts_for_packages(&two_d.packages);
        assert!(two_d_artifacts.contains(&BundleArtifact::Cli));
        assert!(two_d_artifacts.contains(&BundleArtifact::ManagedEngine));
        assert!(two_d_artifacts.contains(&BundleArtifact::ManagedEditor));
        assert!(two_d_artifacts.contains(&BundleArtifact::EditorShell));
        assert!(two_d_artifacts.contains(&BundleArtifact::Launcher));
    }

    #[test]
    fn editor_profiles_list_only_requested_optional_roots() {
        let root = editor_build_profile_root(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .as_path(),
        );
        for profile in list_editor_build_profiles(&root).unwrap() {
            for package in &profile.packages {
                if package == "*" {
                    continue;
                }
                let spec = package_spec(package).unwrap_or_else(|| {
                    panic!(
                        "editor profile {} lists unknown package {package}",
                        profile.id
                    )
                });
                assert_eq!(
                    spec.kind,
                    EnginePackageKind::Optional,
                    "editor profile {} must not list required package {package}",
                    profile.id
                );
            }
        }
    }

    #[test]
    fn full_editor_profile_expands_all_optional_catalog_packages() {
        let root = editor_build_profile_root(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .as_path(),
        );
        let full = resolve_editor_build_profile(&root, "full").unwrap();

        for spec in catalog() {
            if spec.kind == EnginePackageKind::Optional
                && spec.domain != EnginePackageDomain::Editor
            {
                assert!(
                    full.packages.contains(spec.id),
                    "full editor profile should include {}",
                    spec.id
                );
            }
        }
        assert!(full.packages.contains(EDITOR_CORE_PACKAGE));
        assert!(full
            .packages
            .requested()
            .iter()
            .any(|package| package == EDITOR_CORE_PACKAGE));
        assert_eq!(
            full.packages.requested().len(),
            catalog()
                .iter()
                .filter(|spec| {
                    spec.kind == EnginePackageKind::Optional
                        && spec.domain != EnginePackageDomain::Editor
                })
                .count()
                + 1
        );
    }

    #[test]
    fn bundled_template_presets_are_the_3d_and_2d_profiles_in_order() {
        let presets = bundled_template_presets().unwrap();
        let ids = presets
            .iter()
            .map(|preset| preset.id.as_str())
            .collect::<Vec<_>>();
        let labels = presets
            .iter()
            .map(|preset| preset.label.as_str())
            .collect::<Vec<_>>();

        assert_eq!(ids, ["3d", "2d", "core"]);
        assert_eq!(labels, ["Default (3D)", "2D", "Core"]);
    }

    #[test]
    fn default_template_id_is_the_3d_profile() {
        assert_eq!(default_template_id().unwrap(), "3d");
    }

    #[test]
    fn editor_package_build_manifest_reports_missing_packages() {
        let full = resolve_engine_packages(["acacia-render3d"]).unwrap();
        let core = resolve_engine_packages(std::iter::empty::<&str>()).unwrap();
        let manifest = EditorPackageBuildManifest::new("core", &core);

        assert!(!manifest.supports(&full));
        assert_eq!(
            manifest.missing_packages(&full),
            vec!["acacia-render".to_string(), "acacia-render3d".to_string()]
        );
    }

    #[test]
    fn editor_manifest_path_candidates_cover_app_and_plain_binary() {
        let app_exe = Path::new("/tmp/acacia.app/Contents/MacOS/acacia");
        let candidates = editor_package_manifest_candidates_from_executable(app_exe);
        assert_eq!(
            candidates,
            vec![
                PathBuf::from("/tmp/acacia.app/Contents/Resources/editor-package-build.json"),
                PathBuf::from("/tmp/acacia.app/Contents/MacOS/editor-package-build.json")
            ]
        );

        let binary = Path::new("/tmp/target/debug/acacia-editor-shell");
        assert_eq!(
            editor_package_manifest_candidates_from_executable(binary),
            vec![PathBuf::from("/tmp/target/debug/editor-package-build.json")]
        );
    }

    #[test]
    fn engine_package_crate_root_is_a_facade_over_focused_modules() {
        let lib_prefix = include_str!("lib.rs")
            .split("#[cfg(test)]")
            .next()
            .expect("lib source prefix");
        let catalog_src = include_str!("catalog.rs");
        let resolution_src = include_str!("resolution.rs");

        for module in [
            "mod catalog;",
            "mod editor_build_plan;",
            "mod features;",
            "mod managed;",
            "mod manifest;",
            "mod platform;",
            "mod profiles;",
            "mod resolution;",
        ] {
            assert!(lib_prefix.contains(module), "root must register `{module}`");
        }
        assert!(
            !lib_prefix.contains("struct RawEnginePackageSpec"),
            "catalog parsing must not live in the crate root"
        );
        assert!(
            !lib_prefix.contains("fn enable_package("),
            "package dependency resolution must not live in the crate root"
        );
        assert!(
            catalog_src.contains("struct RawEnginePackageSpec"),
            "catalog module must own raw catalog parsing"
        );
        assert!(
            resolution_src.contains("fn enable_package("),
            "resolution module must own dependency closure resolution"
        );
    }

    #[test]
    fn feature_sync_module_delegates_to_focused_submodules() {
        let feature_sync_src = include_str!("feature_sync.rs");
        let cargo_manifest_src = include_str!("feature_sync/cargo_manifest.rs");
        let contracts_src = include_str!("feature_sync/contracts.rs");
        let editor_build_plan_src = include_str!("editor_build_plan.rs");

        for module in ["mod cargo_manifest;", "mod contracts;"] {
            assert!(
                feature_sync_src.contains(module),
                "feature_sync must register `{module}`"
            );
        }

        assert!(
            !feature_sync_src.contains("fn read_cargo_dependencies"),
            "cargo manifest introspection must not live in feature_sync"
        );
        assert!(
            cargo_manifest_src.contains("fn read_cargo_dependencies"),
            "cargo_manifest module must own Cargo.toml dependency parsing"
        );

        assert!(
            !feature_sync_src.contains("fn managed_define_contract_report"),
            "contract reports must not live in feature_sync"
        );
        assert!(
            contracts_src.contains("fn managed_define_contract_report"),
            "contracts module must own the managed-define contract report"
        );

        assert!(
            !feature_sync_src.contains("pub fn resolve_editor_build_plan"),
            "editor build plan resolution must not be defined in feature_sync"
        );
        assert!(
            editor_build_plan_src.contains("pub fn resolve_editor_build_plan"),
            "editor_build_plan module must own build plan resolution"
        );
    }
}
