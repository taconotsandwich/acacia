#[test]
fn project_asset_stem_validation_lives_in_paths_module() {
    let project_src = include_str!("../../project.rs");
    let paths_src = include_str!("../paths.rs");

    assert!(
        paths_src.contains("pub(super) fn normalize_asset_stem("),
        "project path module must own asset stem validation"
    );
    assert!(
        !project_src.contains("fn normalize_asset_stem("),
        "project facade must not own asset stem validation"
    );
}

#[test]
fn player_build_args_maps_options_to_cli_flags() {
    // Defaults: dev profile, host target, not headless.
    assert_eq!(
        player_build_args("/proj", &PlayerBuildOptions::default()),
        vec!["build", "--project", "/proj", "--profile", "dev"],
    );

    // Every option set maps to its flag, in order.
    let full = player_build_args(
        "/proj",
        &PlayerBuildOptions {
            profile: "release".to_string(),
            target: Some("linux".to_string()),
            headless: true,
        },
    );
    assert_eq!(
        full,
        vec![
            "build",
            "--project",
            "/proj",
            "--profile",
            "release",
            "--target",
            "linux",
            "--headless",
        ],
    );
}

fn input_fingerprint_for_source(
    project_dir: &Path,
    source_file: &Path,
) -> acacia_asset::Sha256Digest {
    let target = ImportTarget::default();
    let importers = ImporterRegistry::with_defaults();
    let importer = importers.resolve(source_file).unwrap();
    let settings = importer.settings_schema().defaults();
    let asset_id = acacia_core::AssetId::new();
    let relative = source_file
        .strip_prefix(project_dir)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    let source_key = acacia_asset::AssetKey::project(relative).unwrap();
    let request = acacia_asset::ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source_file.to_string_lossy(),
        project_dir.join("assets").to_string_lossy(),
        settings.clone(),
        target.clone(),
        [(source_key, asset_id)].into_iter().collect(),
    )
    .unwrap();
    let analysis = importer.analyze(&request).unwrap();
    analysis.validate_for(&request).unwrap();
    let identity_salt = compose_importer_fingerprint_salt(
        &importer.metadata(),
        &settings,
        analysis.identity_salt(),
    );
    compute_input_fingerprint(
        source_file,
        analysis.fingerprint_inputs(),
        &identity_salt,
        &target,
    )
    .unwrap()
}

#[cfg(feature = "editor-package-acacia-video")]
fn tiny_gif_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder.set_repeat(Repeat::Infinite).unwrap();
        for color in [Rgba([10, 20, 30, 255]), Rgba([200, 100, 50, 255])] {
            let image = RgbaImage::from_pixel(4, 4, color);
            let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1));
            encoder.encode_frame(frame).unwrap();
        }
    }
    bytes
}

#[test]
fn open_created_project_populates_world_and_assets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();
    let snapshot = state.snapshot();

    assert_eq!(snapshot.project_name, "sample-project");
    assert_eq!(snapshot.project_path, project_dir.display().to_string());
    // The default 3D template seeds a camera and a light alongside the root so
    // a fresh project renders and plays without manual setup.
    let node_names: Vec<&str> = snapshot.nodes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(node_names, ["Root", "Camera", "Directional Light"]);
    assert!(!snapshot.assets.is_empty());
    assert_eq!(snapshot.viewport_status, "Loaded startup world: main");
}

#[test]
fn open_accepts_manifest_path() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let mut state = EditorState::default();

    let info = open_project_into_state(&mut state, project_dir.join("acacia.toml")).unwrap();

    assert_eq!(state.snapshot().project_name, "sample-project");
    assert_eq!(info.project_dir, project_dir);
}

#[test]
fn script_manifest_console_level_is_info_without_scripts() {
    let err = EditorProjectError::BehaviorManifestUnavailable("missing".to_string());
    assert_eq!(
        script_manifest_console_level(false, &err),
        ConsoleLevel::Info
    );
}

#[test]
fn script_manifest_console_level_is_warn_with_scripts() {
    let err = EditorProjectError::BehaviorManifestUnavailable("missing".to_string());
    assert_eq!(
        script_manifest_console_level(true, &err),
        ConsoleLevel::Warn
    );
}

#[test]
fn script_manifest_console_level_is_error_for_other_variants() {
    let invalid = EditorProjectError::BehaviorManifestInvalid("bad json".to_string());
    assert_eq!(
        script_manifest_console_level(true, &invalid),
        ConsoleLevel::Error
    );
    assert_eq!(
        script_manifest_console_level(false, &invalid),
        ConsoleLevel::Error
    );
}

/// Write a behaviour manifest JSON under a fresh project dir and parse it
/// through `load_script_behavior_manifest`, returning the loaded entries.
fn load_behavior_manifest_json(json: &str) -> Result<Vec<ScriptBehaviorEntry>, EditorProjectError> {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();
    let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    write_fieldless_behavior_metadata(&scripts_dir, json);
    load_script_behavior_manifest(&project_dir).map(|(behaviors, _status)| behaviors)
}

fn write_fieldless_behavior_metadata(scripts_dir: &Path, json: &str) {
    let mut manifest = serde_json::from_str::<serde_json::Value>(json).unwrap();
    let behaviors = manifest
        .get_mut("behaviors")
        .and_then(serde_json::Value::as_array_mut)
        .unwrap();
    let mut type_ids = Vec::with_capacity(behaviors.len());
    for behavior in behaviors {
        let behavior = behavior.as_object_mut().unwrap();
        let full_name = behavior
            .get("fullName")
            .and_then(serde_json::Value::as_str)
            .unwrap();
        let type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
        behavior.insert("typeId".to_string(), serde_json::Value::from(type_id));
        type_ids.push(type_id);
    }

    let mut field_map = b"ACSF".to_vec();
    field_map.extend_from_slice(&FIELD_MAP_V1.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&(type_ids.len() as u16).to_le_bytes());
    for type_id in type_ids {
        let field_map_entry = seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id,
            layout_fingerprint: 0,
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        })
        .unwrap();
        field_map.extend_from_slice(&type_id.to_le_bytes());
        field_map.extend_from_slice(&field_map_entry.layout_fingerprint.to_le_bytes());
        field_map.extend_from_slice(&field_map_entry.network_schema_id.to_le_bytes());
        field_map.extend_from_slice(&0u32.to_le_bytes());
        field_map.extend_from_slice(&1u32.to_le_bytes());
        field_map.extend_from_slice(&0u16.to_le_bytes());
        field_map.extend_from_slice(&0u16.to_le_bytes());
        field_map.extend_from_slice(&2u32.to_le_bytes());
        field_map.extend_from_slice(b"{}");
    }
    field_map.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(scripts_dir.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        scripts_dir.join(BEHAVIOR_MANIFEST_FILE),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
}

#[test]
fn behavior_manifest_loader_rejects_swapped_name_id_pairing() {
    let temp = tempfile::tempdir().unwrap();
    let scripts_dir = temp.path().join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    write_fieldless_behavior_metadata(
        &scripts_dir,
        r#"{"schemaVersion":1,"behaviors":[
            {"fullName":"Game.First","name":"First","typeId":1,"callbackMask":0,"dimension":"general"},
            {"fullName":"Game.Second","name":"Second","typeId":2,"callbackMask":0,"dimension":"general"}
        ]}"#,
    );
    let first_id = xxhash_rust::xxh64::xxh64(b"Game.First", 0);
    let second_id = xxhash_rust::xxh64::xxh64(b"Game.Second", 0);
    std::fs::write(
        scripts_dir.join(BEHAVIOR_MANIFEST_FILE),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[
                {{"fullName":"Game.First","name":"First","typeId":{second_id},"callbackMask":0,"dimension":"general"}},
                {{"fullName":"Game.Second","name":"Second","typeId":{first_id},"callbackMask":0,"dimension":"general"}}
            ]}}"#
        ),
    )
    .unwrap();

    let error = load_script_behavior_manifest(temp.path()).unwrap_err();
    assert!(matches!(
        error,
        EditorProjectError::BehaviorManifestInvalid(message)
            if message.contains("canonical xxHash64 ID")
    ));
}

#[test]
fn behavior_manifest_requires_dimension() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            { "fullName": "Game.Stale", "name": "Stale", "typeId": 1, "callbackMask": 0 }
        ]
    }"#;
    assert!(matches!(
        load_behavior_manifest_json(json),
        Err(EditorProjectError::BehaviorManifestInvalid(_))
    ));
}

#[test]
fn behavior_manifest_general_dimension_attaches_anywhere() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "Game.Logic", "name": "Logic", "typeId": 2,
                "callbackMask": 0, "dimension": "general"
            }
        ]
    }"#;
    let behaviors = load_behavior_manifest_json(json).unwrap();
    assert_eq!(behaviors[0].dimension, ScriptDimension::General);
    assert_eq!(behaviors[0].attach_rule(), ScriptAttachRule::Anywhere);
}

#[test]
fn behavior_manifest_2d_dimension_requires_2d() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "Game.Mover2D", "name": "Mover2D", "typeId": 3,
                "callbackMask": 0, "dimension": "2d"
            }
        ]
    }"#;
    let behaviors = load_behavior_manifest_json(json).unwrap();
    assert_eq!(behaviors[0].dimension, ScriptDimension::D2);
    assert_eq!(behaviors[0].attach_rule(), ScriptAttachRule::Requires2D);
}

#[test]
fn behavior_manifest_3d_dimension_requires_3d() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "Game.Mover3D", "name": "Mover3D", "typeId": 4,
                "callbackMask": 0, "dimension": "3d"
            }
        ]
    }"#;
    let behaviors = load_behavior_manifest_json(json).unwrap();
    assert_eq!(behaviors[0].dimension, ScriptDimension::D3);
    assert_eq!(behaviors[0].attach_rule(), ScriptAttachRule::Requires3D);
}

#[test]
fn behavior_manifest_rejects_unknown_dimension_string() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "Game.Weird", "name": "Weird", "typeId": 5,
                "callbackMask": 0, "dimension": "unknown"
            }
        ]
    }"#;
    assert!(matches!(
        load_behavior_manifest_json(json),
        Err(EditorProjectError::BehaviorManifestInvalid(_))
    ));
}

#[test]
fn behavior_manifest_missing_error_uses_project_relative_path() {
    // A brand-new project has no scripts-native output directory at all, so
    // the manifest lookup fails before ever reading a file. The error text
    // must name the manifest's location relative to the project root, not
    // leak the host's absolute temp-dir path (finding N17).
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();

    let err = load_script_behavior_manifest(&project_dir).unwrap_err();
    let EditorProjectError::BehaviorManifestUnavailable(message) = err else {
        panic!("expected BehaviorManifestUnavailable, got {err:?}");
    };
    let expected_relative = Path::new(EDITOR_SCRIPT_OUTPUT_DIR)
        .join(BEHAVIOR_MANIFEST_FILE)
        .display()
        .to_string();
    assert!(
        message.starts_with(&expected_relative),
        "expected message to start with the project-relative manifest path, got: {message}"
    );
    assert!(
        !message.contains(project_dir.to_str().unwrap()),
        "message must not leak the absolute project directory: {message}"
    );
}

#[test]
fn behavior_manifest_rejects_unsupported_schema_version() {
    let json = r#"{
        "schemaVersion": 99,
        "behaviors": [
            {
                "fullName": "Game.Unsupported", "name": "Unsupported", "typeId": 6,
                "callbackMask": 0, "dimension": "3d"
            }
        ]
    }"#;
    assert!(matches!(
        load_behavior_manifest_json(json),
        Err(EditorProjectError::BehaviorManifestInvalid(_))
    ));
}

#[test]
fn behavior_manifest_rejects_subzero_schema_version() {
    let json = r#"{
        "schemaVersion": 0,
        "behaviors": [
            { "fullName": "Game.Old", "name": "Old", "typeId": 7, "callbackMask": 0 }
        ]
    }"#;
    assert!(matches!(
        load_behavior_manifest_json(json),
        Err(EditorProjectError::BehaviorManifestInvalid(_))
    ));
}

#[test]
fn native_manifest_parses_scripts_with_reference_fields() {
    // The native (Rust) manifest carries each script's `#[field]`s inline - there
    // is no sibling descriptor manifest to join. A parsed behaviour must arrive as
    // an ordinary, language-agnostic `ScriptBehaviorEntry`: general dimension (so
    // it attaches anywhere), with a typed field per `#[field]`, including the v1
    // reference fields (`NodeRef` -> `EntityRef`, `AssetRef` -> `AssetRef`) whose
    // honest default is the empty UUID string. That is exactly what lets a Rust
    // script ride the existing attach / seed / field-editor / write-back path.
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "my_game::Spinner",
                "name": "Spinner",
                "typeId": 42,
                "callbackMask": 1,
                "dimension": "general",
                "fields": [
                    {"name": "speed", "displayName": "speed", "ty": {"kind": "u32"}, "defaultValue": 0, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                    {"name": "target", "displayName": "target", "ty": {"kind": "entityRef"}, "defaultValue": "", "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                    {"name": "texture", "displayName": "texture", "ty": {"kind": "assetRef"}, "defaultValue": "", "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
                ]
            }
        ]
    }"#;
    let behaviors = parse_native_script_behaviors(json).unwrap();
    assert_eq!(behaviors.len(), 1);
    let spinner = &behaviors[0];
    assert_eq!(spinner.full_name, "my_game::Spinner");
    assert_eq!(spinner.simple_name, "Spinner");
    assert_eq!(spinner.type_id, 42);
    assert_eq!(spinner.callback_mask, 1);
    assert_eq!(spinner.dimension, ScriptDimension::General);
    assert_eq!(spinner.attach_rule(), ScriptAttachRule::Anywhere);

    let field_types: Vec<(&str, &FieldType)> = spinner
        .fields
        .iter()
        .map(|field| (field.name.as_str(), &field.ty))
        .collect();
    assert_eq!(
        field_types,
        vec![
            ("speed", &FieldType::U32),
            ("target", &FieldType::EntityRef),
            ("texture", &FieldType::AssetRef { asset_type: None }),
        ]
    );
    // The reference fields default to the empty UUID string, so attaching seeds an
    // authored-but-unset picker rather than an omitted key.
    assert_eq!(
        spinner.fields[1].default_value,
        Some(DescriptorValue::new(""))
    );
    assert_eq!(
        spinner.fields[2].default_value,
        Some(DescriptorValue::new(""))
    );
}

#[test]
fn native_manifest_rejects_unsupported_schema_version() {
    let json = r#"{
        "schemaVersion": 99,
        "behaviors": [
            { "fullName": "my_game::Spinner", "name": "Spinner", "typeId": 1, "callbackMask": 0, "dimension": "general" }
        ]
    }"#;
    let error = parse_native_script_behaviors(json).unwrap_err();
    assert!(
        error.contains("schema version"),
        "unexpected error: {error}"
    );
}

#[test]
fn native_manifest_rejects_unknown_dimension() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            { "fullName": "my_game::Spinner", "name": "Spinner", "typeId": 1, "callbackMask": 0, "dimension": "isometric" }
        ]
    }"#;
    let error = parse_native_script_behaviors(json).unwrap_err();
    assert!(error.contains("dimension"), "unexpected error: {error}");
}

#[test]
fn merge_native_behaviors_appends_rust_scripts_to_csharp_list() {
    // Rust (`crate::Type`) and C# (`Ns.Type`) names occupy disjoint spaces, so a
    // merge simply appends and re-sorts: the attach list reads identically to the
    // inspector regardless of a script's language.
    let csharp = ScriptBehaviorEntry {
        full_name: "Game.Mover".to_string(),
        simple_name: "Mover".to_string(),
        type_id: 1,
        callback_mask: 0,
        dimension: ScriptDimension::General,
        fields: Vec::new(),
    };
    let native = ScriptBehaviorEntry {
        full_name: "my_game::Spinner".to_string(),
        simple_name: "Spinner".to_string(),
        type_id: 2,
        callback_mask: 0,
        dimension: ScriptDimension::General,
        fields: Vec::new(),
    };
    let mut behaviors = vec![csharp];
    merge_native_behaviors(&mut behaviors, vec![native]);
    let names: Vec<&str> = behaviors.iter().map(|b| b.full_name.as_str()).collect();
    assert_eq!(names, vec!["Game.Mover", "my_game::Spinner"]);
}

#[test]
fn load_native_script_behaviors_is_empty_when_manifest_absent() {
    // No native manifest is not an error: a project may carry no Rust scripts, or
    // simply have never entered play (the manifest is (re)written on play). It must
    // load as "none", never fail the project open.
    let temp = tempfile::tempdir().unwrap();
    let behaviors = load_native_script_behaviors(temp.path()).unwrap();
    assert!(behaviors.is_empty());
}

#[test]
fn open_rust_only_project_lists_native_behaviors_and_keeps_picker_available() {
    // A project whose scripts are native Rust has no C# behaviour manifest, yet the
    // Inspector's attach list must still list the Rust scripts and must not be
    // flagged "unavailable". Prove the open path merges the native manifest and
    // clears the discovery error even when the C# manifest is entirely absent.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("rusty-project");
    scaffold::create_project(
        &project_dir,
        "rusty-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    assert!(
        !project_dir.join("assets/scripts").exists(),
        "3d-minimal must begin without managed scripts"
    );
    let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(
        scripts_dir.join(NATIVE_BEHAVIOR_MANIFEST_FILE),
        r#"{
            "schemaVersion": 1,
            "behaviors": [
                {
                    "fullName": "rusty_project::Spinner",
                    "name": "Spinner",
                    "typeId": 7,
                    "callbackMask": 1,
                    "dimension": "general",
                    "fields": [
                        {"name": "speed", "displayName": "speed", "ty": {"kind": "u32"}, "defaultValue": 0, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
                    ]
                }
            ]
        }"#,
    )
    .unwrap();

    let state = open_first_project(&project_dir);
    let snapshot = state.snapshot();
    assert!(
        snapshot.script_behavior_discovery_error.is_none(),
        "a Rust-only project must not flag the attach picker unavailable: {:?}",
        snapshot.script_behavior_discovery_error,
    );
    let names: Vec<&str> = snapshot
        .script_behaviors
        .iter()
        .map(|behavior| behavior.full_name.as_str())
        .collect();
    assert_eq!(names, vec!["rusty_project::Spinner"]);
    assert_eq!(snapshot.script_behaviors[0].fields.len(), 1);
}

#[test]
fn parses_script_field_descriptors_keyed_by_full_name() {
    // A descriptor manifest as shipped metadata extraction writes it: one `script://`-keyed
    // entry per script, carrying typed fields with defaults; engine component
    // descriptors (non-`script://` keys) are ignored.
    let mover_id = DescriptorKey::new("script://GameAssembly/Game.Mover")
        .unwrap()
        .descriptor_id();
    let transform_id = DescriptorKey::new("acacia.core.Transform3D")
        .unwrap()
        .descriptor_id();
    let target_type_id = xxhash_rust::xxh64::xxh64(b"Game.EnemyTarget", 0);
    let json = r#"{
        "schemaVersion": $SCHEMA_V1,
        "components": [
            {
                "id": "$MOVER_ID",
                "key": "script://GameAssembly/Game.Mover",
                "name": "Mover",
                "displayName": "Mover",
                "category": "scripting",
                "dimension": "any",
                "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                "fields": [
                    {"name": "speed", "displayName": "Speed", "ty": {"kind": "f32"}, "defaultValue": 3.5, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                    {"name": "mode", "displayName": "Mode", "ty": {"kind": "enum", "variants": ["Idle", "Run"]}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                    {"name": "target", "displayName": "Target", "ty": {"kind": "reference", "contract": {"declared_type": "Game.ITarget", "implementers": [{"full_name": "Game.EnemyTarget", "type_id": $TARGET_TYPE_ID}]}}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
                ]
            },
            {
                "id": "$TRANSFORM_ID",
                "key": "acacia.core.Transform3D",
                "name": "Transform3D",
                "displayName": "Transform3D",
                "category": "core",
                "dimension": "any",
                "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
                "fields": []
            }
        ]
    }"#
    .replace(
        "$SCHEMA_V1",
        &acacia_api_manifest::DescriptorManifest::SCHEMA_V1.to_string(),
    )
    .replace("$MOVER_ID", &mover_id.to_string())
        .replace("$TRANSFORM_ID", &transform_id.to_string())
        .replace("$TARGET_TYPE_ID", &target_type_id.to_string());
    let by_name = parse_script_field_descriptors(&json);
    assert_eq!(by_name.len(), 1, "only the script:// entry is harvested");
    let fields = by_name.get("Game.Mover").expect("Game.Mover fields");
    assert_eq!(fields.len(), 3);
    assert_eq!(fields[0].name, "speed");
    assert_eq!(fields[0].ty, FieldType::F32);
    assert_eq!(fields[0].default_value, Some(DescriptorValue::new(3.5_f64)));
    assert_eq!(
        fields[1].ty,
        FieldType::Enum {
            variants: vec!["Idle".to_string(), "Run".to_string()]
        }
    );
    let FieldType::Reference { contract } = &fields[2].ty else {
        panic!("target must parse as a reference field");
    };
    assert_eq!(contract.declared_type, "Game.ITarget");
    assert_eq!(contract.implementers[0].full_name, "Game.EnemyTarget");
    assert_eq!(contract.implementers[0].type_id, target_type_id);
}
