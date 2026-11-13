#[test]
fn project_asset_stem_validation_lives_in_paths_module() {
    let project_src = include_str!("../../project.rs");
    let paths_src = include_str!("../../project/paths.rs");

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
            output_path: Some("artifacts/player".into()),
            startup_node_asset: Some("assets/start.acacia".into()),
            aot: Some(true),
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
            "--server",
            "--output-path",
            "artifacts/player",
            "--startup-node-asset",
            "assets/start.acacia",
            "--aot",
            "true",
        ],
    );
}

#[test]
fn player_build_spawns_the_resolved_cli_not_the_running_exe() {
    let build_src = include_str!("../../project/build.rs");

    assert!(
        build_src.contains("platform::resolve_acacia_binary()"),
        "the player build must resolve the bundled acacia CLI, not spawn the host process"
    );
    assert!(
        !build_src.contains("std::env::current_exe()"),
        "spawning current_exe re-launches acacia-editor-app in every shipped layout"
    );
}

fn import_action_for_source(
    service: &acacia_import::ProjectImportService,
    source_file: &Path,
    asset_id: AssetId,
) -> acacia_asset::ImportActionIdentity {
    let target = ImportTarget::default();
    let outcome = service.import_file(source_file).unwrap();
    assert_eq!(outcome.asset_id, asset_id);
    let store = acacia_asset::ProjectImportStore::open(service.project_root()).unwrap();
    store
        .manifest(&target)
        .and_then(|manifest| manifest.record_for_output(asset_id))
        .map(|record| record.action.clone())
        .expect("imported source action")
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
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path the test hands in.
    let project_dir = temp.path().canonicalize().unwrap().join("sample-project");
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
    let project_dir = temp.path().canonicalize().unwrap().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let mut state = EditorState::default();

    let (info, _) = open_project_into_state(&mut state, project_dir.join("acacia.toml")).unwrap();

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
    assert_eq!(
        behaviors[0].descriptor.dimension,
        ScriptDimension::General.component_dimension()
    );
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
    assert_eq!(
        behaviors[0].descriptor.dimension,
        ScriptDimension::D2.component_dimension()
    );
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
    assert_eq!(
        behaviors[0].descriptor.dimension,
        ScriptDimension::D3.component_dimension()
    );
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
    let json = serde_json::json!({
        "schemaVersion": u32::MAX,
        "behaviors": [
            {
                "fullName": "Game.Unsupported", "name": "Unsupported", "typeId": 6,
                "callbackMask": 0, "dimension": "3d"
            }
        ]
    })
    .to_string();
    assert!(matches!(
        load_behavior_manifest_json(&json),
        Err(EditorProjectError::BehaviorManifestInvalid(_))
    ));
}

/// One native behaviour manifest entry as `acacia-editor-manifest` writes it:
/// a Rust script with its whole descriptor, carrying `fields` (descriptor
/// field JSON) inline.
fn native_behavior_json(
    full_name: &str,
    name: &str,
    type_id: u64,
    callback_mask: u16,
    fields: serde_json::Value,
) -> serde_json::Value {
    let mut descriptor = serde_json::to_value(acacia_api_desc::component_descriptor!(
        DescriptorKey::new(format!("script://Rust/{full_name}")).unwrap(),
        name,
        name,
        acacia_api_desc::ComponentCategory::Scripting,
        acacia_api_desc::ComponentClassification::authoring(),
        acacia_api_desc::ComponentDimension::Any,
    ))
    .unwrap();
    descriptor["fields"] = fields;
    serde_json::json!({
        "fullName": full_name,
        "name": name,
        "typeId": type_id,
        "callbackMask": callback_mask,
        "descriptor": descriptor,
    })
}

#[test]
fn native_manifest_parses_scripts_with_reference_fields() {
    // The native (Rust) manifest carries each script's descriptor inline - there
    // is no sibling descriptor manifest to join. A parsed behaviour must arrive as
    // an ordinary, language-agnostic `ScriptBehaviorEntry`: any dimension (so it
    // attaches anywhere), with a typed field per `#[field]`, including the v1
    // reference fields (`NodeRef` -> `EntityRef`, `AssetRef` -> `AssetRef`) whose
    // honest default is the empty UUID string. That is exactly what lets a Rust
    // script ride the existing attach / seed / field-editor / write-back path.
    let json = serde_json::json!({
        "schemaVersion": 1,
        "behaviors": [native_behavior_json(
            "my_game::Spinner",
            "Spinner",
            42,
            1,
            serde_json::json!([
                {"name": "speed", "displayName": "speed", "ty": {"kind": "u32"}, "defaultValue": 0, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                {"name": "target", "displayName": "target", "ty": {"kind": "entityRef"}, "defaultValue": "", "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                {"name": "texture", "displayName": "texture", "ty": {"kind": "assetRef"}, "defaultValue": "", "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
            ]),
        )],
    })
    .to_string();
    let behaviors = parse_native_script_behaviors(&json).unwrap();
    assert_eq!(behaviors.len(), 1);
    let spinner = &behaviors[0];
    assert_eq!(spinner.full_name, "my_game::Spinner");
    assert_eq!(spinner.simple_name, "Spinner");
    assert_eq!(spinner.type_id, 42);
    assert_eq!(spinner.callback_mask, 1);
    assert_eq!(
        spinner.descriptor.dimension,
        acacia_api_desc::ComponentDimension::Any
    );
    assert_eq!(spinner.attach_rule(), ScriptAttachRule::Anywhere);

    let field_types: Vec<(&str, &FieldType)> = spinner
        .descriptor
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
        spinner.descriptor.fields[1].default_value,
        Some(DescriptorValue::new(""))
    );
    assert_eq!(
        spinner.descriptor.fields[2].default_value,
        Some(DescriptorValue::new(""))
    );
}

#[test]
fn native_manifest_rejects_unsupported_schema_version() {
    let json = serde_json::json!({
        "schemaVersion": u32::MAX,
        "behaviors": [native_behavior_json("my_game::Spinner", "Spinner", 1, 0, serde_json::json!([]))],
    })
    .to_string();
    let error = parse_native_script_behaviors(&json).unwrap_err();
    assert_eq!(
        error,
        format!(
            "native behavior manifest: unsupported version {}; expected 1",
            u32::MAX
        )
    );
}

#[test]
fn native_manifest_rejects_unknown_dimension() {
    let mut behavior =
        native_behavior_json("my_game::Spinner", "Spinner", 1, 0, serde_json::json!([]));
    behavior["descriptor"]["dimension"] = "isometric".into();
    let json = serde_json::json!({ "schemaVersion": 1, "behaviors": [behavior] }).to_string();
    let error = parse_native_script_behaviors(&json).unwrap_err();
    assert!(error.contains("isometric"), "unexpected error: {error}");
}

#[test]
fn native_manifest_rejects_a_descriptor_whose_id_is_not_its_key() {
    let mut behavior =
        native_behavior_json("my_game::Spinner", "Spinner", 1, 0, serde_json::json!([]));
    behavior["descriptor"]["key"] = "script://Rust/my_game::Other".into();
    let json = serde_json::json!({ "schemaVersion": 1, "behaviors": [behavior] }).to_string();
    let error = parse_native_script_behaviors(&json).unwrap_err();
    assert!(
        error.contains("my_game::Spinner has an invalid descriptor"),
        "unexpected error: {error}"
    );
}

#[test]
fn load_native_script_behaviors_is_empty_when_manifest_absent() {
    // No native manifest is not an error: a project may carry no Rust scripts, or
    // simply have no built plugins yet. It must load as "none", never fail the
    // project open.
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
        !project_dir.join("assets/scripts/csharp").exists(),
        "sample-3d-minimal must begin without managed scripts"
    );
    let scripts_dir = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(
        scripts_dir.join(NATIVE_BEHAVIOR_MANIFEST_FILE),
        serde_json::json!({
            "schemaVersion": 1,
            "behaviors": [native_behavior_json(
                "rusty_project::Spinner",
                "Spinner",
                7,
                1,
                serde_json::json!([
                    {"name": "speed", "displayName": "speed", "ty": {"kind": "u32"}, "defaultValue": 0, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
                ]),
            )],
        })
        .to_string(),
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
    assert_eq!(snapshot.script_behaviors[0].descriptor.fields.len(), 1);
}

#[test]
fn behavior_manifest_carries_a_renamed_script_s_former_names() {
    let json = r#"{
        "schemaVersion": 1,
        "behaviors": [
            {
                "fullName": "Game.Walker", "name": "Walker", "typeId": 5,
                "callbackMask": 0, "dimension": "general", "formerNames": ["Game.Mover"]
            }
        ]
    }"#;
    let behaviors = load_behavior_manifest_json(json).unwrap();
    assert_eq!(behaviors[0].former_names, ["Game.Mover"]);
    assert!(behaviors[0].is_named("Game.Mover"));
    assert!(behaviors[0].is_named("Game.Walker"));
}
