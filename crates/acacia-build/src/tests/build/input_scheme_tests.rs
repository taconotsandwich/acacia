#[cfg(feature = "acacia-input")]
#[test]
fn cached_input_assets_are_revalidated_after_only_project_schemes_change() {
    for labeled in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let id = AssetId::new();
        let grouping = if labeled {
            format!("\n[assets.labels]\ncontrols=[\"{id}\"]\n[assets.content_groups.controls]\nlabels=[\"controls\"]\ncompression=\"none\"\n")
        } else {
            String::new()
        };
        std::fs::write(root.join("input-validation.acaprj"), format!("[project]\n[engine.packages]\nenabled=[\"acacia-input\"]\n{grouping}")).unwrap();
        let table: acacia_binary::Table = toml::from_str(
            r#"
type = "acacia.input.inputactionmap"
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"
"#,
        )
        .unwrap();
        let payload = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(table)).unwrap();
        let output = publish_import_output(
            root,
            &test_target(),
            PublishedOutput {
                primary_asset_id: id,
                asset_id: id,
                subasset: None,
                type_name: "acacia.input.inputactionmap",
                dependencies: &[],
                references: &[],
            },
            "controls.bin",
            &payload,
        );
        write_project_registry(root, &format!("schema = {FIXTURE_REGISTRY_SCHEMA}\n[[assets]]\nid=\"{id}\"\npath=\"assets/controls.acaciadata\"\nkey=\"project://assets/controls.acaciadata\"\ntype_name=\"acacia.input.inputactionmap\"\n[assets.importer]\nimporter_id=\"acaciadata\"\n[assets.importer.settings]\n"));
        write_settings_file(
            root,
            "settings/project/input.acaciadata",
            "[input.schemes.KeyboardMouse]\nrequires=[\"Keyboard\",\"Mouse\"]\ndefault=true\n",
        );
        let context = BuildContext::new(
            root,
            BuildProfile::Dev,
            TargetPlatform::Linux,
            RuntimeRole::Client,
            None,
        )
        .unwrap();
        step_copy_project_settings(&context).unwrap();
        step_write_runtime_manifest(&context).unwrap();
        build_and_pack_content_groups(&context).unwrap();
        write_settings_file(
            root,
            "settings/project/input.acaciadata",
            "[input.schemes.Touch]\nrequires=[\"TouchScreen\"]\ndefault=true\n",
        );
        step_copy_project_settings(&context).unwrap();
        step_write_runtime_manifest(&context).unwrap();
        let Err(error) = build_and_pack_content_groups(&context) else {
            panic!("cached input bindings must still name a declared scheme");
        };
        assert!(
            matches!(
                error,
                BuildError::ContentGroups(ref inner)
                    if matches!(
                        inner.as_ref(),
                        crate::error::ContentGroupBuildError::InputAssetConfig { path, source }
                            if path == "assets/controls.acaciadata"
                                && matches!(
                                    source,
                                    acacia_input::config::InputConfigError::UndeclaredScheme(scheme)
                                        if scheme == "KeyboardMouse"
                                )
                    )
            ),
            "unexpected error: {error:?}"
        );
        assert_eq!(std::fs::read(output).unwrap(), payload);
    }
}

#[cfg(feature = "acacia-input")]
#[test]
fn stale_staged_input_schemes_are_ignored_when_the_current_build_excludes_input_settings() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let id = AssetId::new();
    let write_manifest = |enabled: &str| {
        std::fs::write(
            root.join("input-selection.acaprj"),
            format!("[project]\n[engine.packages]\nenabled={enabled}\n"),
        )
        .unwrap();
    };
    write_manifest("[\"acacia-input\"]");
    let table: acacia_binary::Table = toml::from_str(
        r#"
type = "acacia.input.inputactionmap"
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"
"#,
    )
    .unwrap();
    let payload = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(table)).unwrap();
    publish_import_output(
        root,
        &test_target(),
        PublishedOutput {
            primary_asset_id: id,
            asset_id: id,
            subasset: None,
            type_name: "acacia.input.inputactionmap",
            dependencies: &[],
            references: &[],
        },
        "controls.bin",
        &payload,
    );
    write_project_registry(root, &format!("schema = {FIXTURE_REGISTRY_SCHEMA}\n[[assets]]\nid=\"{id}\"\npath=\"assets/controls.acaciadata\"\nkey=\"project://assets/controls.acaciadata\"\ntype_name=\"acacia.input.inputactionmap\"\n[assets.importer]\nimporter_id=\"acaciadata\"\n[assets.importer.settings]\n"));
    write_settings_file(
        root,
        "settings/project/input.acaciadata",
        "[input.schemes.KeyboardMouse]\nrequires=[\"Keyboard\",\"Mouse\"]\ndefault=true\n",
    );
    let initial = BuildContext::new(root, BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Client, None).unwrap();
    step_copy_project_settings(&initial).unwrap();
    step_write_runtime_manifest(&initial).unwrap();
    build_and_pack_content_groups(&initial).unwrap();
    let staged = std::fs::read(
        initial
            .paths.product_dir()
            .join("data/settings/project/input.acaciadata"),
    )
    .unwrap();
    // Project data validation reads the authored settings file the selection
    // lists, never the staged copy: a changed scheme fails without restaging.
    write_settings_file(
        root,
        "settings/project/input.acaciadata",
        "[input.schemes.Touch]\nrequires=[\"TouchScreen\"]\ndefault=true\n",
    );
    let Err(authored) = step_validate_input_maps(&initial) else {
        panic!("the authored schemes must be validated, not the staged copy");
    };
    assert!(
        matches!(
            authored,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::InputAssetConfig { .. }
                )
        ),
        "unexpected error: {authored:?}"
    );
    write_settings_file(
        root,
        "settings/project/input.acaciadata",
        "[input.schemes.KeyboardMouse]\nrequires=[\"Keyboard\",\"Mouse\"]\ndefault=true\n",
    );
    write_manifest("[]");
    let current = BuildContext::new(root, BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Client, None).unwrap();
    let stale_path = current
        .paths.product_dir()
        .join("data/settings/project/input.acaciadata");
    std::fs::create_dir_all(stale_path.parent().unwrap()).unwrap();
    std::fs::write(&stale_path, &staged).unwrap();
    step_copy_project_settings(&current).unwrap();
    step_write_runtime_manifest(&current).unwrap();
    assert!(stale_path.is_file());
    assert!(!decode_runtime_manifest(&current)
        .project_settings
        .iter()
        .any(|name| name == "settings/project/input.acaciadata"));
    let Err(error) = build_and_pack_content_groups(&current) else {
        panic!("stale staged schemes cannot authorize a cached asset");
    };
    assert!(
        matches!(
            error,
            BuildError::ContentGroups(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::ContentGroupBuildError::AssetTypeNeedsPackage { path, packages, .. }
                        if path == "assets/controls.acaciadata"
                            && packages == &["acacia-input".to_owned()]
                )
        ),
        "unexpected error: {error:?}"
    );
}

#[cfg(feature = "acacia-input")]
#[test]
fn a_bad_input_map_fails_the_project_data_stage_before_scripts_compile() {
    for declare_scheme in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let id = AssetId::new();
        std::fs::write(
            root.join("early-input.acaprj"),
            "[project]\n[engine.packages]\nenabled=[\"acacia-input\"]\n",
        )
        .unwrap();
        let table: acacia_binary::Table = toml::from_str(
            r#"
type = "acacia.input.inputactionmap"
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"
"#,
        )
        .unwrap();
        let payload = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(table)).unwrap();
        publish_import_output(
            root,
            &test_target(),
            PublishedOutput {
                primary_asset_id: id,
                asset_id: id,
                subasset: None,
                type_name: "acacia.input.inputactionmap",
                dependencies: &[],
                references: &[],
            },
            "controls.bin",
            &payload,
        );
        let registry = format!(
            "schema = {FIXTURE_REGISTRY_SCHEMA}\n[[assets]]\nid=\"{id}\"\npath=\"assets/controls.acaciadata\"\n\
             key=\"project://assets/controls.acaciadata\"\ntype_name=\"acacia.input.inputactionmap\"\n\
             [assets.importer]\nimporter_id=\"acaciadata\"\n[assets.importer.settings]\n"
        );
        write_project_registry(root, &registry);
        if declare_scheme {
            write_settings_file(
                root,
                "settings/project/input.acaciadata",
                "[input.schemes.KeyboardMouse]\nrequires=[\"Keyboard\",\"Mouse\"]\ndefault=true\n",
            );
        }
        let context =
            BuildContext::new(root, BuildProfile::Dev, TargetPlatform::Linux, RuntimeRole::Client, None).unwrap();
        let mut output = Vec::new();
        let mut progress = BuildProgress::new(&mut output, 2);
        let result = validate_project_data(&mut progress, &context);
        let stage_ids: Vec<String> = progress.into_stages().into_iter().map(|stage| stage.stage).collect();
        assert_eq!(stage_ids, vec!["validate_project_data"]);
        if declare_scheme {
            result.unwrap();
        } else {
            assert!(
                matches!(
                    result,
                    Err(BuildError::ContentGroups(ref inner))
                        if matches!(
                            inner.as_ref(),
                            crate::error::ContentGroupBuildError::InputAssetConfig { path, .. }
                                if path == "assets/controls.acaciadata"
                        )
                ),
                "unexpected result: {result:?}"
            );
        }
    }
}
