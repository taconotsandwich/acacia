#[test]
fn project_caches_authoritative_reference_editor_metadata_and_refreshes_it_on_open_and_build() {
    use acacia_script_fields::field_map::{reflection::seal_field_map_metadata_layout_fingerprints, DynamicFieldDefault, FieldBlobEntry, FieldMapMetadata, FieldMapResource, ReferenceTypeEntry};

    let full_name = "Game.EnemyTarget";
    let type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
    let owner_name = "Game.Owner";
    let owner_type_id = xxhash_rust::xxh64::xxh64(owner_name.as_bytes(), 0);
    let field_map = FieldMapResource::from_metadata(
        seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![FieldBlobEntry {
                network_schema_id: 0,
                type_id: owner_type_id,
                layout_fingerprint: 0,
                blob_size: 0,
                blob_alignment: 1,
                fields: Vec::new(),
                dynamic_fields: Vec::new(),
                default_blob: Vec::new(),
                dynamic_defaults: Vec::new(),
            }],
            reference_types: vec![ReferenceTypeEntry {
                full_name: full_name.to_string(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    network_schema_id: 0,
                    type_id,
                    layout_fingerprint: 0,
                    blob_size: 3,
                    blob_alignment: 1,
                    fields: Vec::new(),
                    dynamic_fields: Vec::new(),
                    default_blob: vec![1, 2, 3],
                    dynamic_defaults: vec![DynamicFieldDefault {
                        name: "Label".to_string(),
                        bytes: vec![4, 5],
                    }],
                },
            }],
            reference_contracts: Vec::new(),
            reference_bindings: Vec::new(),
        })
        .unwrap(),
    );
    let metadata = reference_editor_metadata_from_field_map(&field_map);
    let defaults = metadata.type_defaults();
    assert_eq!(defaults.len(), 1);
    assert_eq!(defaults[0].full_name, full_name);
    assert_eq!(defaults[0].type_id, type_id);
    assert_eq!(defaults[0].fixed, [1, 2, 3]);
    assert_eq!(defaults[0].dynamic["Label"], [4, 5]);
    assert_eq!(metadata.owner_layouts().len(), 1);
    assert_eq!(
        metadata.owner_layouts()[&owner_type_id].type_id,
        owner_type_id
    );
    assert!(!metadata.schema().is_empty());

    let lifecycle = include_str!("../../project/lifecycle.rs");
    assert!(lifecycle.contains("state.set_reference_editor_metadata(reference_metadata);"));
    assert!(lifecycle.contains("state.validate_and_sweep_reference_graphs()?;"));
    let build = include_str!("../../project/build.rs");
    assert!(build.contains("reference_metadata = load_reference_editor_metadata(project_dir)?;"));
    assert!(build.contains("state.set_reference_editor_metadata(outcome.reference_metadata);"));
    assert!(build.contains("state.validate_and_sweep_reference_graphs()?;"));
}

#[test]
fn parse_script_descriptors_rejects_undecodable_field() {
    let json = r#"{
        "schemaVersion": $SCHEMA,
        "components": [{
            "id": "00000000-0000-0000-0000-000000000001",
            "key": "script://GameAssembly/Game.Mover",
            "name": "Mover", "displayName": "Mover", "category": "scripting", "dimension": "any",
            "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
            "fields": [
                {"name": "ok", "displayName": "Ok", "ty": {"kind": "i32"}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}},
                {"name": "future", "displayName": "Future", "ty": {"kind": "hypercube"}, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
            ]
        }]
    }"#
    .replace(
        "$SCHEMA",
        &acacia_api_manifest::DescriptorManifest::SCHEMA.to_string(),
    );
    let by_name = parse_script_descriptors(&json);
    assert!(by_name.is_empty());
}

#[test]
fn parse_script_descriptors_tolerates_malformed_manifest() {
    assert!(parse_script_descriptors("not json").is_empty());
    assert!(parse_script_descriptors("{}").is_empty());
    assert!(parse_script_descriptors(&format!(
        r#"{{"schemaVersion":{schema},"components":[]}}"#,
        schema = acacia_api_manifest::DescriptorManifest::SCHEMA
    )).is_empty());
}

#[test]
fn load_script_behavior_manifest_attaches_descriptor_fields_by_full_name() {
    // End to end: both manifests present in the scripts-native dir. The loaded
    // behaviour entry carries the descriptor fields matched by full name.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();
    let scripts_dir = project_dir.join(EDITOR_SCRIPTS_NATIVE_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    write_fieldless_behavior_metadata(
        &scripts_dir,
        &format!(
        r#"{{"schemaVersion": {schema}, "behaviors": [
            {{"fullName": "Game.Mover", "name": "Mover", "typeId": 1, "callbackMask": 0, "dimension": "general"}}
        ]}}"#,
        schema = acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA
    ),
    );
    std::fs::write(
        scripts_dir.join(DESCRIPTOR_MANIFEST_FILE),
        r#"{"schemaVersion": $SCHEMA, "components": [{
            "id": "$MOVER_ID",
            "key": "script://GameAssembly/Game.Mover",
            "name": "Mover", "displayName": "Mover", "category": "scripting", "dimension": "any",
            "classification": {"authoring": true, "runtimeOnly": false, "hidden": false, "serializable": true, "scriptVisible": true},
            "fields": [
                {"name": "speed", "displayName": "Speed", "ty": {"kind": "f32"}, "defaultValue": 1.0, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
            ]
        }]}"#
            .replace(
                "$SCHEMA",
                &acacia_api_manifest::DescriptorManifest::SCHEMA.to_string(),
            )
            .replace(
                "$MOVER_ID",
                &DescriptorKey::new("script://GameAssembly/Game.Mover")
                    .unwrap()
                    .descriptor_id()
                    .to_string(),
            ),
    )
    .unwrap();

    let (behaviors, status) = load_script_behavior_manifest(&project_dir).unwrap();
    assert_eq!(status, DescriptorManifestStatus::Loaded);
    assert_eq!(behaviors.len(), 1);
    assert_eq!(behaviors[0].descriptor.fields.len(), 1);
    assert_eq!(behaviors[0].descriptor.fields[0].name, "speed");
}

#[test]
fn load_script_behavior_manifest_without_descriptor_manifest_leaves_fields_empty() {
    // A behaviour manifest with no sibling descriptor manifest still loads:
    // every script simply has no inspector fields.
    let behaviors = load_behavior_manifest_json(
        &format!(
        r#"{{"schemaVersion": {schema}, "behaviors": [
            {{"fullName": "Game.Mover", "name": "Mover", "typeId": 1, "callbackMask": 0, "dimension": "general"}}
        ]}}"#,
        schema = acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA
    ),
    )
    .unwrap();
    assert_eq!(behaviors.len(), 1);
    assert!(behaviors[0].descriptor.fields.is_empty());
}

#[test]
fn behavior_manifest_mirrors_require_exact_v1_records() {
    for json in [
        &format!(
        r#"{{"schemaVersion":{schema},"behaviors":[],"unexpected":true}}"#,
        schema = acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA
    ),
        &format!(
        r#"{{"schemaVersion":{schema},"behaviors":[{{"fullName":"Game.Mover","name":"Mover","typeId":1,
             "callbackMask":0,"dimension":"general","unexpected":true}}]}}"#,
        schema = acacia_script_fields::field_map::BEHAVIOR_MANIFEST_SCHEMA
    ),
    ] {
        assert!(load_behavior_manifest_json(json).is_err());
    }

    let mut behavior = native_behavior_json("game::Mover", "Mover", 1, 0, serde_json::json!([]));
    let valid = serde_json::json!({
        "schemaVersion": acacia_api_manifest::NATIVE_MANIFEST_SCHEMA,
        "behaviors": [behavior.clone()],
    });
    assert!(parse_native_script_behaviors(&valid.to_string()).is_ok());
    behavior["unexpected"] = true.into();
    for json in [
        format!(
        r#"{{"schemaVersion":{schema},"behaviors":[],"unexpected":true}}"#,
        schema = acacia_api_manifest::NATIVE_MANIFEST_SCHEMA
    ),
        serde_json::json!({
            "schemaVersion": acacia_api_manifest::NATIVE_MANIFEST_SCHEMA,
            "behaviors": [behavior],
        })
        .to_string(),
    ] {
        assert!(parse_native_script_behaviors(&json).is_err());
    }
}

#[test]
fn load_script_descriptors_reports_absent_when_no_manifest() {
    // No descriptor_manifest.json next to the behaviour manifest: the load is
    // tolerant (empty map) but the status records *why* so the caller can warn.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();
    std::fs::create_dir_all(project_dir.join(EDITOR_SCRIPTS_NATIVE_DIR)).unwrap();
    let (fields, status) = load_script_descriptors(&project_dir);
    assert!(fields.is_empty());
    assert_eq!(status, DescriptorManifestStatus::Absent);
}

#[test]
fn load_script_descriptors_reports_broken_when_manifest_unparseable() {
    // An unparseable descriptor manifest must surface as Broken (not silently
    // empty), preserving the parse failure so the user can diagnose it.
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().to_path_buf();
    let scripts_dir = project_dir.join(EDITOR_SCRIPTS_NATIVE_DIR);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(
        scripts_dir.join(DESCRIPTOR_MANIFEST_FILE),
        "{ this is not valid json",
    )
    .unwrap();
    let (fields, status) = load_script_descriptors(&project_dir);
    assert!(fields.is_empty());
    let DescriptorManifestStatus::Broken(path, reason) = &status else {
        panic!("expected a broken descriptor manifest");
    };
    assert!(!reason.is_empty());
    assert!(reason.contains("parse error"));
    let (level, message) = descriptor_status_console(&status, true).unwrap();
    assert_eq!(level, ConsoleLevel::Error);
    assert!(message.contains(&path.display().to_string()));
    assert!(message.contains(reason));
}

#[test]
fn load_script_descriptors_reports_broken_for_inexact_manifest_objects() {
    let key = DescriptorKey::new("script://GameAssembly/Game.ReferenceHolder").unwrap();
    let reference_with_extra_property = format!(
        r#"{{
            "schemaVersion": {},
            "components": [{{
                "id": "{}",
                "key": "{}",
                "name": "ReferenceHolder",
                "displayName": "ReferenceHolder",
                "category": "scripting",
                "dimension": "any",
                "classification": {{
                    "authoring": true,
                    "runtimeOnly": false,
                    "hidden": false,
                    "serializable": true,
                    "scriptVisible": true
                }},
                "fields": [{{
                    "name": "target",
                    "displayName": "Target",
                    "ty": {{
                        "kind": "reference",
                        "contract": {{
                            "declared_type": "Game.ITarget",
                            "implementers": []
                        }},
                        "unexpected": true
                    }},
                    "visibility": {{
                        "serializable": true,
                        "editorVisible": true,
                        "scriptVisible": true
                    }}
                }}]
            }}]
        }}"#,
        acacia_api_manifest::DescriptorManifest::SCHEMA,
        key.descriptor_id(),
        key.as_str()
    );

    let schema_version = acacia_api_manifest::DescriptorManifest::SCHEMA;
    for manifest in [
        format!(r#"{{"schemaVersion":{schema_version}}}"#),
        format!(r#"{{"schemaVersion":{schema_version},"components":[],"unexpected":true}}"#),
        reference_with_extra_property,
    ] {
        let temp = tempfile::tempdir().unwrap();
        let scripts_dir = temp.path().join(EDITOR_SCRIPTS_NATIVE_DIR);
        std::fs::create_dir_all(&scripts_dir).unwrap();
        std::fs::write(scripts_dir.join(DESCRIPTOR_MANIFEST_FILE), manifest).unwrap();

        let (fields, status) = load_script_descriptors(temp.path());
        assert!(fields.is_empty());
        assert!(matches!(status, DescriptorManifestStatus::Broken(_, _)));
    }
}

#[test]
fn descriptor_status_console_is_silent_when_loaded() {
    assert!(descriptor_status_console(&DescriptorManifestStatus::Loaded, true).is_none());
}

#[test]
fn descriptor_status_console_absent_is_silent_without_behaviours() {
    // A never-built project (no behaviours) has nothing to warn about yet.
    assert!(descriptor_status_console(&DescriptorManifestStatus::Absent, false).is_none());
}

#[test]
fn descriptor_status_console_absent_warns_with_behaviours() {
    // Behaviours but no descriptors = stale/partial build -> Warn + remedy.
    let (level, message) =
        descriptor_status_console(&DescriptorManifestStatus::Absent, true).unwrap();
    assert_eq!(level, ConsoleLevel::Warn);
    assert!(message.contains("Build Scripts"));
    assert!(message.contains("descriptor_manifest.json"));
}

#[test]
fn descriptor_status_console_broken_errors_naming_path() {
    let path = PathBuf::from("/proj/scripts-native/descriptor_manifest.json");
    let reason = "validation error: descriptor id mismatch".to_string();
    let (level, message) = descriptor_status_console(
        &DescriptorManifestStatus::Broken(path.clone(), reason.clone()),
        true,
    )
    .unwrap();
    assert_eq!(level, ConsoleLevel::Error);
    assert!(message.contains(&path.display().to_string()));
    assert!(message.contains(&reason));
    assert!(message.contains("Build Scripts"));
}

fn open_first_project(project_dir: &Path) -> EditorState {
    let mut state = EditorState::default();
    open_project_into_state(&mut state, project_dir, None).unwrap();
    state
}

fn scripting_console_levels(state: &EditorState) -> Vec<ConsoleLevel> {
    state
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "scripting")
        .map(|entry| entry.level)
        .collect()
}

#[test]
fn open_project_with_authored_scripts_reports_manifest_as_warning() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let script_path = project_dir.join("assets/scripts/csharp/SampleBehaviour.cs");
    std::fs::create_dir_all(script_path.parent().unwrap()).unwrap();
    std::fs::write(&script_path, "public sealed class SampleBehaviour {}\n").unwrap();

    let state = open_first_project(&project_dir);

    assert!(
        state
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.kind == "acacia.asset.script"),
        "authored C# source should register as a Script asset",
    );
    let levels = scripting_console_levels(&state);
    assert!(
        levels.contains(&ConsoleLevel::Warn),
        "expected a Warn scripting entry, got {levels:?}",
    );
    assert!(
        !levels.contains(&ConsoleLevel::Error),
        "manifest-missing must not be reported as an error, got {levels:?}",
    );
}

#[test]
fn open_fresh_project_without_scripts_reports_manifest_as_info() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();

    let state = open_first_project(&project_dir);
    let snapshot = state.snapshot();
    let script_assets = snapshot
        .assets
        .iter()
        .filter(|asset| asset.kind == "acacia.asset.script")
        .collect::<Vec<_>>();

    assert!(script_assets.is_empty(), "sample-3d-minimal must not seed scripts");
    let levels = scripting_console_levels(&state);
    assert!(
        levels.contains(&ConsoleLevel::Info),
        "expected an Info scripting entry, got {levels:?}",
    );
    assert!(
        !levels.contains(&ConsoleLevel::Error) && !levels.contains(&ConsoleLevel::Warn),
        "no-scripts manifest-missing must stay informational, got {levels:?}",
    );
}

#[test]
fn open_rejects_startup_world_outside_project() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "sample-project"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[build]
startup_world = "../outside.acacia"
"#,
    )
    .unwrap();
    let mut state = EditorState::default();

    let result = open_project_into_state(&mut state, &project_dir, None);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
}

#[cfg(unix)]
#[test]
fn open_rejects_startup_world_symlink_outside_project() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    scaffold::create_project(
        &project_dir,
        "sample-project",
        scaffold::ScaffoldOptions::default(),
    )
    .unwrap();
    let outside_world = temp.path().join("outside.acacia");
    std::fs::write(&outside_world, "outside").unwrap();
    std::os::unix::fs::symlink(
        &outside_world,
        project_dir.join("assets/worlds/outside-link.acacia"),
    )
    .unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        r#"[project]
name = "sample-project"

[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[build]
startup_world = "assets/worlds/outside-link.acacia"
"#,
    )
    .unwrap();
    let mut state = EditorState::default();

    let result = open_project_into_state(&mut state, &project_dir, None);

    assert!(matches!(
        result,
        Err(EditorProjectError::InvalidProjectRelativePath(_))
    ));
}

#[test]
fn create_rejects_manifest_path() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();

    let result = create_project_into_state(&mut state, temp.path().join("acacia.toml"), None);

    assert!(matches!(result, Err(EditorProjectError::InvalidPath(_))));
}

#[test]
fn create_default_template_skips_csharp_scripts() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("default-game");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, None).unwrap();

    assert!(
        !project_dir
            .join("assets/scripts/csharp/DefaultGame.csproj")
            .exists(),
        "sample-3d-minimal must not scaffold a .csproj"
    );
    assert!(
        !project_dir
            .join("assets/scripts/csharp/SampleBehaviour.cs")
            .exists(),
        "sample-3d-minimal must not scaffold SampleBehaviour.cs"
    );
}

#[test]
fn create_2d_template_skips_csharp_scripts() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("two-d-game");
    let mut state = EditorState::default();

    create_project_into_state(&mut state, &project_dir, Some("sample-2d-minimal".to_string())).unwrap();

    assert!(
        !project_dir.join("assets/scripts/csharp/TwoDGame.csproj").exists(),
        "2D template must not scaffold a .csproj"
    );
    assert!(
        !project_dir
            .join("assets/scripts/csharp/SampleBehaviour.cs")
            .exists(),
        "2D template must not scaffold SampleBehaviour.cs"
    );
    // The 2D manifest opts into the 2D plugin group so the project still
    // opens cleanly after scaffolding.
    assert_eq!(state.snapshot().project_name, "two-d-game");
}

#[test]
fn native_behavior_manifest_resolves_a_renamed_rust_script_and_saves_its_current_name() {
    let mut behavior = native_behavior_json(
        "game::Walker",
        "Walker",
        1,
        0,
        serde_json::json!([
            {"name": "speed", "displayName": "speed", "ty": {"kind": "u32"}, "defaultValue": 0, "visibility": {"serializable": true, "editorVisible": true, "scriptVisible": true}}
        ]),
    );
    behavior["formerNames"] = serde_json::json!(["game::Mover"]);
    let behaviors = parse_native_script_behaviors(
        &serde_json::json!({
            "schemaVersion": acacia_api_manifest::NATIVE_MANIFEST_SCHEMA,
            "behaviors": [behavior],
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(behaviors[0].former_names, ["game::Mover"]);
    assert!(behaviors[0].is_named("game::Mover") && behaviors[0].is_named("game::Walker"));

    let mut state = EditorState::default();
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "main".to_string(),
        format_version: acacia_node::NODE_FILE_FORMAT,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/main.acacia", &header);
    let node_id = Uuid::new_v4().to_string();
    let mut node = Node::new(&node_id, "Walker");
    node.scripts.insert(
        "game::Mover".to_string(),
        acacia_binary::Value::Table(
            [("speed".to_string(), acacia_binary::Value::Integer(7))]
                .into_iter()
                .collect(),
        ),
    );
    state.set_nodes(vec![node]);
    state.set_script_behavior_manifest(behaviors, None);
    state
        .set_node_script_field(&node_id, "game::Mover", "speed", "8")
        .unwrap();

    let saved = state.to_node_file().unwrap();
    assert_eq!(
        saved.nodes[0].scripts.keys().collect::<Vec<_>>(),
        ["game::Walker"],
        "a save writes the Rust script's current name"
    );
    assert_eq!(
        saved.nodes[0].scripts["game::Walker"]["speed"].as_integer(),
        Some(8)
    );
}
