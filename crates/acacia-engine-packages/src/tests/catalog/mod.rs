use super::*;

#[test]
fn catalog_hash_includes_server_runtime_features() {
    let original = *package_spec("acacia-core").unwrap();
    let mut changed = original;
    changed.server_runtime_features = &["different-server-feature"];

    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[changed], ""));
}

#[test]
fn catalog_hash_includes_settings_providers() {
    let original = *package_spec("acacia-core").unwrap();
    let mut changed = original;
    changed.settings_providers = &["different_provider"];

    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[changed], ""));
}

#[test]
fn catalog_hash_includes_asset_types() {
    let original = *package_spec("acacia-core").unwrap();
    let mut changed = original;
    changed.asset_types = &["different.type"];

    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[changed], ""));
}

#[test]
fn catalog_hash_includes_server_dropped_dependencies() {
    let hash = |dropped: &'static [DroppedDependencies]| {
        let mut spec = facade_probe_spec();
        spec.server_dropped_dependencies = dropped;
        catalog_hash_for(&[spec], "")
    };
    let hashes = [
        hash(&[]),
        hash(&[DroppedDependencies {
            asset_type: "probe.tileset",
            dependency_types: &["probe.material"],
        }]),
        hash(&[DroppedDependencies {
            asset_type: "probe.mesh",
            dependency_types: &["probe.material"],
        }]),
        hash(&[DroppedDependencies {
            asset_type: "probe.tileset",
            dependency_types: &["probe.texture"],
        }]),
    ];
    assert_eq!(hashes.iter().collect::<HashSet<_>>().len(), hashes.len(), "{hashes:?}");
}

#[test]
fn a_package_drops_server_dependencies_only_of_the_types_it_loads() {
    let probe = |fields: &str| {
        let fields = format!("server_runtime_features = [\"probe\"]\nasset_types = [\"probe.tileset\"]\n{fields}");
        raw_package(&fields)
    };
    let mut renderer = raw_package("asset_types = [\"probe.material\"]");
    renderer.id = "acacia-probe-rendering".to_owned();
    let declared = probe("server_dropped_dependencies = { \"probe.tileset\" = [\"probe.material\"] }");
    validate_server_dropped_dependencies(&[declared, renderer]);

    let materials = || raw_package("asset_types = [\"probe.material\"]");
    for (package, reason) in [
        (
            raw_package(concat!(
                "asset_types = [\"probe.tileset\"]\n",
                "server_dropped_dependencies = { \"probe.tileset\" = [\"probe.material\"] }",
            )),
            "does not run on a server",
        ),
        (
            probe("server_dropped_dependencies = { \"probe.material\" = [\"probe.material\"] }"),
            "not among its asset types",
        ),
        (
            probe("server_dropped_dependencies = { \"probe.tileset\" = [] }"),
            "names no server dependency",
        ),
        (
            probe("server_dropped_dependencies = { \"probe.tileset\" = [\"probe.material\", \"probe.material\"] }"),
            "more than once",
        ),
        (
            probe("server_dropped_dependencies = { \"probe.tileset\" = [\"probe.unknown\"] }"),
            "a type no package loads",
        ),
    ] {
        let packages = [package, materials()];
        let panic = std::panic::catch_unwind(|| validate_server_dropped_dependencies(&packages)).unwrap_err();
        let message = panic.downcast_ref::<String>().unwrap();
        assert!(message.contains(reason), "{message}");
    }
}

#[test]
fn catalog_parses_settings_providers_from_the_catalog_source() {
    let providers = |id: &str| package_spec(id).unwrap().settings_providers;

    assert_eq!(providers("acacia-input"), ["input"]);
    assert_eq!(providers("acacia-rendering"), ["render_pipeline", "sort_layers"]);
    assert_eq!(providers("acacia-navigation2d"), ["navigation", "navigation2d"]);
    assert_eq!(providers("acacia-navigation3d"), ["navigation", "navigation3d"]);
    assert!(providers("acacia-navigation").is_empty());
    assert!(providers("acacia-core").is_empty());
}

#[test]
fn settings_are_read_by_a_game_that_runs_a_package_providing_them() {
    let reads = |running: &[&str], key: &str| {
        let running: Vec<String> = running.iter().map(|package| (*package).to_owned()).collect();
        engine_packages_read_settings(&running, key)
    };

    assert!(reads(&["acacia-core", "acacia-input"], "input"));
    assert!(!reads(&["acacia-core", "acacia-audio"], "input"));
    assert!(!reads(&[], "input"));

    assert_eq!(
        settings_provider_packages("navigation").collect::<Vec<_>>(),
        ["acacia-navigation2d", "acacia-navigation3d"]
    );
    assert!(reads(&["acacia-navigation2d"], "navigation"));
    assert!(reads(&["acacia-navigation3d"], "navigation"));
    assert!(!reads(&["acacia-navigation3d"], "navigation2d"));
    assert!(!reads(&["acacia-navigation"], "navigation"));
}

#[test]
fn settings_no_package_provides_are_always_read() {
    for key in ["player", "tags", "a_projects_own"] {
        assert_eq!(settings_provider_packages(key).next(), None, "{key}");
        assert!(engine_packages_read_settings(&[], key), "{key}");
    }
}

/// A catalog-independent spec: the facade hash contracts below prove the
/// hash function covers their field for any spec, without inspecting the
/// authored catalog source.
fn facade_probe_spec() -> EnginePackageSpec {
    EnginePackageSpec {
        id: "acacia-probe",
        display_name: "Probe",
        description: "facade hash probe",
        kind: EnginePackageKind::Optional,
        domain: EnginePackageDomain::Feature,
        requires: &[],
        crates: &[],
        editor_crates: &[],
        editor_runtime_crates: &[],
        bundle_artifacts: &[],
        runtime_features: &[],
        server_runtime_features: &[],
        settings_providers: &[],
        asset_types: &[],
        server_dropped_dependencies: &[],
        import_features: &[],
        editor_features: &[],
        editor_manifest_features: &[],
        editor_runtime_features: &[],
        editor_app_features: &[],
        facade_features: &[],
        runtime_feature_entries: &[],
        import_feature_entries: &[],
        editor_manifest_feature_entries: &[],
        editor_runtime_feature_entries: &[],
        editor_cli_feature_entries: &[],
        build_feature_entries: &[],
        import_cli_feature_entries: &[],
        test_runner_feature_entries: &[],
        cli_feature_entries: &[],
        editor_app_feature_entries: &[],
        facade_feature_entries: &[],
    }
}

#[test]
fn catalog_hash_includes_facade_features() {
    let original = facade_probe_spec();
    let mut changed = original;
    changed.facade_features = &["different-facade-feature"];

    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[changed], ""));
}

#[test]
fn catalog_hash_includes_facade_feature_entries() {
    let original = facade_probe_spec();
    let mut changed = original;
    changed.facade_feature_entries = &["different-facade-entry"];

    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[changed], ""));
}

#[test]
fn catalog_hash_includes_editor_runtime_features() {
    let original = facade_probe_spec();
    let mut changed = original;
    changed.editor_runtime_features = &["editor-package-acacia-probe"];

    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[changed], ""));

    let mut changed = original;
    changed.editor_runtime_feature_entries = &["dep:acacia-probe"];

    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[changed], ""));
}

#[test]
fn editor_cli_links_the_editor_crates_its_package_entries_depend_on() {
    let mut spec = facade_probe_spec();
    spec.editor_features = &["editor-package-acacia-probe"];
    spec.editor_crates = &["acacia-probe-editor", "acacia-probe-shell"];
    spec.editor_cli_feature_entries = &["dep:acacia-probe-editor", "acacia-probe-editor/host"];
    let entries =
        crate::features::generated_cargo_feature_entries_for_spec(crate::CargoFeatureContext::EditorCli, &spec);
    assert!(entries.iter().any(|entry| entry == "dep:acacia-probe-editor"));
    assert!(entries.iter().any(|entry| entry == "acacia-probe-editor/host"));
    // The catalog's graph package links its route-serving editor crate.
    let graph = crate::features::generated_cargo_feature_entries_for_spec(
        crate::CargoFeatureContext::EditorCli,
        package_spec("acacia-graph").unwrap(),
    );
    assert!(
        graph.iter().any(|entry| entry == "acacia-graph-editor/host"),
        "{graph:?}"
    );
    let links = crate::editor_crate_links::editor_crate_links_for(&[spec], crate::CargoFeatureContext::EditorCli);
    assert!(
        links.ends_with(
            "    #[cfg(feature = \"editor-package-acacia-probe\")]\n    acacia_probe_editor::register(_registry);\n}\n"
        ),
        "{links}"
    );
    assert!(!links.contains("acacia_probe_shell"), "{links}");
    let original = spec;
    spec.editor_cli_feature_entries = &[];
    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[spec], ""));
}

#[test]
fn catalog_hash_includes_managed_source_rules() {
    assert_ne!(
        catalog_hash_for(&[], "first rules"),
        catalog_hash_for(&[], "changed rules")
    );
}

#[test]
fn catalog_hash_includes_editor_crates() {
    let original = facade_probe_spec();
    let mut changed = original;
    changed.editor_crates = &["acacia-probe-editor"];

    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[changed], ""));
}

#[test]
fn catalog_hash_includes_editor_runtime_crates() {
    let original = facade_probe_spec();
    let mut changed = original;
    changed.editor_runtime_crates = &["acacia-probe-editor"];
    assert_ne!(catalog_hash_for(&[original], ""), catalog_hash_for(&[changed], ""));
}

fn raw_package(fields: &str) -> RawEnginePackageSpec {
    let header = concat!(
        "id = \"acacia-probe\"\n",
        "display_name = \"Probe\"\n",
        "description = \"\"\n",
        "kind = \"optional\"\n",
        "domain = \"feature\"",
    );
    toml::from_str(&format!("{header}\n{fields}")).unwrap()
}

#[test]
fn editor_crates_are_the_packages_own_and_need_an_editor_feature() {
    validate_editor_crates(&raw_package(concat!(
        "crates = [\"acacia-probe\", \"acacia-probe-editor\"]\n",
        "editor_crates = [\"acacia-probe-editor\"]\n",
        "editor_features = [\"editor-package-acacia-probe\"]",
    )));
    validate_editor_crates(&raw_package("crates = [\"acacia-probe\"]"));

    for (fields, reason) in [
        (
            "crates = [\"acacia-probe-editor\"]\neditor_runtime_crates = [\"acacia-probe-editor\"]",
            "not among its editor crates",
        ),
        (
            concat!(
                "crates = [\"acacia-probe\"]\n",
                "editor_crates = [\"acacia-probe-editor\"]\n",
                "editor_features = [\"editor-package-acacia-probe\"]",
            ),
            "not among its crates",
        ),
        (
            "crates = [\"acacia-probe-editor\"]\neditor_crates = [\"acacia-probe-editor\"]",
            "no editor feature",
        ),
    ] {
        let package = raw_package(fields);
        let panic = std::panic::catch_unwind(|| validate_editor_crates(&package)).unwrap_err();
        let message = panic.downcast_ref::<String>().unwrap();
        assert!(message.contains(reason), "{message}");
    }
}

#[test]
fn editor_crates_link_into_the_editor_app_under_their_plugin_names() {
    let mut spec = facade_probe_spec();
    spec.editor_features = &["editor-package-acacia-probe"];
    spec.editor_app_features = &["editor-package-acacia-probe"];
    spec.editor_app_feature_entries = &["acacia-probe-editor/world-view"];
    spec.editor_crates = &["acacia-probe-editor"];

    assert_eq!(
        crate::features::generated_cargo_feature_entries_for_spec(crate::CargoFeatureContext::EditorApp, &spec),
        ["acacia-probe-editor/world-view", "dep:acacia-probe-editor"]
    );
    assert!(
        crate::features::generated_cargo_feature_entries_for_spec(crate::CargoFeatureContext::PlayChild, &spec)
            .is_empty()
    );
    let links = crate::editor_crate_links::editor_crate_links_for(&[spec], crate::CargoFeatureContext::EditorApp);
    assert!(
        links.ends_with(concat!(
            "    #[cfg(feature = \"editor-package-acacia-probe\")]\n",
            "    {\n",
            "        acacia_probe_editor::register(_registry);\n",
            "        _registry.add(acacia_editor_protocol::LinkedPackageEditor {\n",
            "            plugin: \"acacia_probe_editor\",\n",
            "        });\n",
            "    }\n",
            "}\n",
        )),
        "{links}"
    );
    assert_eq!(crate::editor_plugin_name("acacia-probe-editor"), "acacia_probe_editor");
}

#[test]
fn an_editor_crate_shared_by_two_packages_links_once_under_either_feature() {
    let mut first = facade_probe_spec();
    first.editor_app_features = &["editor-package-acacia-probe-navigation2d"];
    first.editor_crates = &["acacia-probe-core-editor"];
    let mut second = first;
    second.editor_app_features = &["editor-package-acacia-probe-navigation3d"];

    let links =
        crate::editor_crate_links::editor_crate_links_for(&[first, second], crate::CargoFeatureContext::EditorApp);
    assert!(
        links.ends_with(concat!(
            "    #[cfg(any(\n",
            "        feature = \"editor-package-acacia-probe-navigation2d\",\n",
            "        feature = \"editor-package-acacia-probe-navigation3d\"\n",
            "    ))]\n",
            "    {\n",
            "        acacia_probe_core_editor::register(_registry);\n",
            "        _registry.add(acacia_editor_protocol::LinkedPackageEditor {\n",
            "            plugin: \"acacia_probe_core_editor\",\n",
            "        });\n",
            "    }\n",
            "}\n",
        )),
        "{links}"
    );
    assert_eq!(links.matches("::register(_registry);").count(), 1, "{links}");
    assert_eq!(
        links
            .matches("_registry.add(acacia_editor_protocol::LinkedPackageEditor {")
            .count(),
        1,
        "{links}"
    );
}

#[test]
fn the_generated_editor_crate_links_stay_in_the_order_rustfmt_keeps() {
    let links = crate::editor_crate_links::editor_crate_links_source(crate::CargoFeatureContext::EditorApp);
    let crates: Vec<_> = links
        .lines()
        .filter_map(|line| {
            line.strip_prefix("        ")
                .and_then(|line| line.strip_suffix("::register(_registry);"))
        })
        .collect();
    let mut sorted = crates.clone();
    sorted.sort_unstable();
    assert!(!crates.is_empty());
    assert_eq!(crates, sorted);
}

#[test]
fn editor_app_links_register_every_catalog_editor_crate_once_under_its_plugin_name() {
    let expected = crate::editor_plugins_for_packages(catalog().iter().map(|spec| spec.id));
    assert!(!expected.is_empty());

    let links = crate::editor_crate_links::editor_crate_links_source(crate::CargoFeatureContext::EditorApp);
    let mut register_calls = Vec::new();
    let mut linked_entries = Vec::new();
    for line in links.lines() {
        if let Some(plugin) = line
            .strip_prefix("        ")
            .and_then(|line| line.strip_suffix("::register(_registry);"))
        {
            register_calls.push(plugin.to_owned());
        }
        if let Some(plugin) = line
            .strip_prefix("            plugin: \"")
            .and_then(|line| line.strip_suffix("\","))
        {
            linked_entries.push(plugin.to_owned());
        }
    }

    let expected_vec: Vec<String> = expected.iter().cloned().collect();
    assert_eq!(register_calls, expected_vec);
    assert_eq!(linked_entries, expected_vec);
    assert_eq!(
        links
            .matches("_registry.add(acacia_editor_protocol::LinkedPackageEditor {")
            .count(),
        expected.len()
    );
}

#[test]
fn editor_runtime_crates_link_into_the_play_child_with_their_runtime_half() {
    let mut spec = facade_probe_spec();
    spec.editor_runtime_features = &["editor-package-acacia-probe-runtime"];
    spec.editor_crates = &["acacia-probe-editor", "acacia-probe-shell"];
    spec.editor_runtime_crates = &["acacia-probe-editor"];
    assert_eq!(
        crate::features::generated_cargo_feature_entries_for_spec(crate::CargoFeatureContext::PlayChild, &spec),
        ["dep:acacia-probe-editor", "acacia-probe-editor/runtime"]
    );
    let links = crate::editor_crate_links::editor_crate_links_for(&[spec], crate::CargoFeatureContext::PlayChild);
    assert!(
        links.ends_with(concat!(
            "    #[cfg(feature = \"editor-package-acacia-probe-runtime\")]\n",
            "    acacia_probe_editor::register(_registry);\n}\n",
        )),
        "{links}"
    );
    assert!(!links.contains("acacia_probe_shell"), "{links}");
    let package = raw_package(concat!(
        "crates = [\"acacia-probe-editor\"]\n",
        "editor_crates = [\"acacia-probe-editor\"]\n",
        "editor_runtime_crates = [\"acacia-probe-editor\"]\n",
        "editor_features = [\"editor-package-acacia-probe\"]",
    ));
    validate_editor_crates(&package);
}

#[test]
fn the_play_child_links_each_package_under_its_play_child_features() {
    let mut runtime = facade_probe_spec();
    runtime.editor_runtime_features = &["editor-package-acacia-probe"];
    let mut shared = facade_probe_spec();
    shared.id = "acacia-probe-shared";
    shared.editor_runtime_features = &["probe-2d", "probe-3d"];
    let mut bare = facade_probe_spec();
    bare.id = "acacia-probe-bare";

    let table =
        crate::editor_crate_links::linked_packages_for(&[runtime, shared, bare], crate::CargoFeatureContext::PlayChild);
    assert!(
        table.ends_with(concat!(
            "pub const LINKED_PACKAGES: &[&str] = &[\n",
            "    #[cfg(feature = \"editor-package-acacia-probe\")]\n",
            "    \"acacia-probe\",\n",
            "    #[cfg(any(feature = \"probe-2d\", feature = \"probe-3d\"))]\n",
            "    \"acacia-probe-shared\",\n",
            "];\n",
        )),
        "{table}"
    );
}

#[test]
fn an_unknown_package_names_no_editor_plugins() {
    assert!(crate::editor_plugins_for_packages(["unknown-package"]).is_empty());
}

#[test]
fn required_package_editor_crates_need_no_package_feature_and_link_with_editor_core() {
    let raw_required = |fields: &str| -> RawEnginePackageSpec {
        toml::from_str(&format!(
            concat!(
                "id = \"acacia-probe\"\n",
                "display_name = \"Probe\"\n",
                "description = \"\"\n",
                "kind = \"required\"\n",
                "domain = \"core\"\n",
                "{}"
            ),
            fields
        ))
        .unwrap()
    };
    validate_editor_crates(&raw_required(concat!(
        "crates = [\"acacia-probe\", \"acacia-probe-editor\"]\n",
        "editor_crates = [\"acacia-probe-editor\"]\n",
        "editor_runtime_crates = [\"acacia-probe-editor\"]",
    )));
    let invalid = raw_required(concat!(
        "crates = [\"acacia-probe-editor\"]\n",
        "editor_crates = [\"acacia-probe-editor\"]\n",
        "editor_features = [\"editor-package-acacia-probe\"]",
    ));
    let panic = std::panic::catch_unwind(|| validate_editor_crates(&invalid)).unwrap_err();
    let message = panic.downcast_ref::<String>().unwrap();
    assert!(message.contains("must not declare editor features"), "{message}");

    let mut required = facade_probe_spec();
    required.id = "acacia-probe-core";
    required.kind = EnginePackageKind::Required;
    required.domain = EnginePackageDomain::Core;
    required.editor_crates = &["acacia-probe-editor"];
    required.editor_runtime_crates = &["acacia-probe-editor"];
    required.editor_app_feature_entries = &["acacia-probe-editor/host", "acacia-probe-editor/shell"];
    required.editor_cli_feature_entries = &["dep:acacia-probe-editor", "acacia-probe-editor/host"];

    let mut editor = facade_probe_spec();
    editor.id = crate::EDITOR_CORE_PACKAGE;
    editor.editor_features = &["editor-package-acacia-editor"];
    editor.editor_runtime_features = &["editor-package-acacia-editor"];
    editor.editor_app_features = &["editor-package-acacia-editor"];

    let specs = [required, editor];
    for (context, expected) in [
        (
            crate::CargoFeatureContext::EditorApp,
            vec![
                "acacia-editor-manifest/editor-package-acacia-editor",
                "dep:acacia-probe-editor",
                "acacia-probe-editor/host",
                "acacia-probe-editor/shell",
            ],
        ),
        (
            crate::CargoFeatureContext::EditorCli,
            vec![
                "acacia-editor-manifest/editor-package-acacia-editor",
                "dep:acacia-probe-editor",
                "acacia-probe-editor/host",
            ],
        ),
        (
            crate::CargoFeatureContext::PlayChild,
            vec![
                "acacia-editor-manifest?/editor-package-acacia-editor",
                "dep:acacia-probe-editor",
                "acacia-probe-editor/runtime",
            ],
        ),
    ] {
        assert_eq!(
            crate::features::generated_cargo_feature_entries_for_spec_in(context, &editor, &specs),
            expected,
            "{context:?}"
        );
    }

    for (context, expected_cfg) in [
        (
            crate::CargoFeatureContext::EditorApp,
            concat!(
                "#[cfg(feature = \"editor-package-acacia-editor\")]\n",
                "    {\n",
                "        acacia_probe_editor::register(_registry);\n",
                "        _registry.add(acacia_editor_protocol::LinkedPackageEditor {\n",
                "            plugin: \"acacia_probe_editor\",\n",
                "        });\n",
                "    }",
            ),
        ),
        (
            crate::CargoFeatureContext::EditorCli,
            "#[cfg(feature = \"editor-package-acacia-editor\")]\n    acacia_probe_editor::register(_registry);",
        ),
        (
            crate::CargoFeatureContext::PlayChild,
            "#[cfg(feature = \"editor-package-acacia-editor\")]\n    acacia_probe_editor::register(_registry);",
        ),
    ] {
        let links = crate::editor_crate_links::editor_crate_links_for(&specs, context);
        assert!(links.contains(expected_cfg), "{context:?}:\n{links}");
    }
}
