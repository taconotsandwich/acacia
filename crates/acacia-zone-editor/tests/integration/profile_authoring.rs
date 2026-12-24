//! Tests for dynamic schema discovery, all 11 `SettingValueKind`s, validation, lossless
//! unknown blocks, undoable `ZoneProfile` editing, and explicit runtime cloning.

use std::collections::HashSet;

use acacia_core::{AssetId, Color};
use acacia_core::{
    SettingBlend, SettingEnumValue, SettingField, SettingRange, SettingSchema, SettingValue, SettingValueKind,
};
use acacia_ecs::World;
use acacia_editor::project::{
    create_material_asset, create_project_into_state, set_project_asset_field_journaled, write_node_asset,
};
use acacia_editor::session::{EditorCommandStatus, EditorSession};
use acacia_editor::state::EditorState;
use acacia_editor_protocol::ensure_editor_registry_with;
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings};
use acacia_scripting_core::zone_schema_records::{ZoneSchemaDeclaration, collect_zone_schemas};
use acacia_zone::{ZoneProfile, ZoneResolveMode};
use acacia_zone_editor::profile::document::{
    ZoneProfileDocument, ZoneProfileError, clone_profile, clone_profile_document_bytes, clone_runtime_profile,
};
use acacia_zone_editor::profile::inspector::{
    clone_zone_profile_asset, create_zone_profile_asset, inspector_fields_with_providers, is_zone_profile_type,
};
use acacia_zone_editor::profile::schema::{ZoneSchemaCatalog, ZoneSchemaOrigin};

const ZONE_PROFILE_TYPE_NAME: &str = "acacia.zone.zoneprofile";

fn all_kinds_schema() -> SettingSchema {
    let default_asset: AssetId = "11111111-1111-1111-1111-111111111111".parse().unwrap();
    SettingSchema {
        type_name: "Test.AllKinds".to_string(),
        fields: vec![
            SettingField::new(
                "enabled".into(),
                SettingValueKind::Bool,
                SettingValue::Bool(false),
                SettingBlend::Step,
                "Enabled".into(),
                String::new(),
                None,
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "priority_bias".into(),
                SettingValueKind::I32,
                SettingValue::I32(0),
                SettingBlend::Step,
                "Priority Bias".into(),
                "steps".into(),
                Some(SettingRange::new(Some(-10.0), Some(10.0)).unwrap()),
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "sample_count".into(),
                SettingValueKind::U32,
                SettingValue::U32(4),
                SettingBlend::Step,
                "Sample Count".into(),
                "samples".into(),
                Some(SettingRange::new(Some(1.0), Some(64.0)).unwrap()),
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "exposure".into(),
                SettingValueKind::F32,
                SettingValue::F32(1.0),
                SettingBlend::Lerp,
                "Exposure".into(),
                "EV".into(),
                Some(SettingRange::new(Some(-4.0), Some(8.0)).unwrap()),
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "wind_2d".into(),
                SettingValueKind::Vec2,
                SettingValue::Vec2(glam::Vec2::new(1.0, 0.0)),
                SettingBlend::Lerp,
                "Wind 2D".into(),
                "m/s".into(),
                None,
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "gravity".into(),
                SettingValueKind::Vec3,
                SettingValue::Vec3(glam::Vec3::new(0.0, -9.8, 0.0)),
                SettingBlend::Lerp,
                "Gravity".into(),
                "m/s^2".into(),
                None,
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "vignette".into(),
                SettingValueKind::Vec4,
                SettingValue::Vec4(glam::Vec4::new(0.5, 0.5, 0.25, 1.0)),
                SettingBlend::Lerp,
                "Vignette".into(),
                String::new(),
                None,
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "tint".into(),
                SettingValueKind::Color,
                SettingValue::Color(Color::new(0.8, 0.6, 0.4, 1.0)),
                SettingBlend::Lerp,
                "Tint".into(),
                "sRGB".into(),
                None,
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "mode".into(),
                SettingValueKind::Enum,
                SettingValue::Enum(0),
                SettingBlend::Step,
                "Blend Mode".into(),
                String::new(),
                None,
                vec![SettingEnumValue::new("Soft", 0), SettingEnumValue::new("Hard", 1)],
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "curve_ref".into(),
                SettingValueKind::AssetReference,
                SettingValue::AssetReference(default_asset),
                SettingBlend::Step,
                "Curve Asset".into(),
                String::new(),
                None,
                Vec::new(),
                Some("acacia.node.nodeasset".into()),
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "channel".into(),
                SettingValueKind::NameReference,
                SettingValue::NameReference("default".into()),
                SettingBlend::Step,
                "Channel".into(),
                String::new(),
                None,
                Vec::new(),
                None,
                Some("zone.channel".into()),
                Vec::new(),
            )
            .unwrap(),
        ],
    }
}

fn managed_manifest_json(schema: &SettingSchema) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "schemaVersion": acacia_scripting_core::zone_schema_records::MANAGED_ZONE_MANIFEST_SCHEMA,
        "schemas": [{
            "typeName": schema.type_name,
            "resolveMode": ZoneResolveMode::Normalized,
            "fields": schema.fields.iter().map(|f| serde_json::json!({
                "name": f.name,
                "valueKind": f.value_kind,
                "blend": f.blend,
                "label": f.label,
                "units": f.units,
                "range": f.range,
                "enumValues": f.enum_values,
                "assetType": f.asset_type,
                "nameScope": f.name_scope,
            })).collect::<Vec<_>>()
        }]
    }))
    .unwrap()
}

fn publish_good_node_asset(service: &acacia_import::ProjectImportService, state: &mut EditorState) -> AssetId {
    let header_id = "22222222-2222-2222-2222-222222222222".parse::<AssetId>().unwrap();
    let node_id = "33333333-3333-3333-3333-333333333333".parse::<AssetId>().unwrap();
    let node_file = NodeFile {
        header: NodeHeader {
            id: header_id.value(),
            name: "GoodCurve".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: node_id.value(),
            name: "GoodCurve".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    let (_, path) = write_node_asset(service, state, "good_curve", &node_file).unwrap();
    state
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .parse()
        .unwrap()
}

#[test]
fn schema_discovery_filters_builtins_by_enabled_packages_and_loads_native_plus_managed() {
    // Verify linked schema collection never fails even when no optional engine override crates are linked.
    let _linked_builtin = collect_zone_schemas().expect("collect linked engine schemas");

    let mk_decl = |owner: &str, type_name: &str| -> ZoneSchemaDeclaration {
        let schema = SettingSchema {
            type_name: type_name.to_string(),
            fields: vec![
                SettingField::new(
                    "strength".into(),
                    SettingValueKind::F32,
                    SettingValue::F32(1.0),
                    SettingBlend::Lerp,
                    "Strength".into(),
                    String::new(),
                    None,
                    Vec::new(),
                    None,
                    None,
                    Vec::new(),
                )
                .unwrap(),
            ],
        };
        ZoneSchemaDeclaration {
            owner: owner.to_string(),
            schema: acacia_binary::binary_value::encode(
                &acacia_binary::to_value(acacia_zone::__private::SchemaBody::new(
                    &schema,
                    ZoneResolveMode::Ordered,
                ))
                .unwrap(),
            )
            .unwrap(),
        }
    };
    let builtin = vec![
        mk_decl("acacia-core", "Core.SampleZone"),
        mk_decl("acacia-post", "Post.SampleBloom"),
        mk_decl("acacia-material", "Material.SampleTint"),
    ];

    // Core-only enabled crates filter out optional post/material schemas.
    let core_crates = HashSet::from([
        "acacia-core".to_string(),
        "acacia-ecs".to_string(),
        "acacia-zone".to_string(),
    ]);
    let filtered = ZoneSchemaCatalog::from_sources(&builtin, &[], &[], Some(&core_crates));
    assert!(filtered.get("Core.SampleZone").is_some());
    assert!(
        !filtered
            .entries
            .values()
            .any(|entry| entry.origin == ZoneSchemaOrigin::Builtin
                && (entry.owner == "acacia-post" || entry.owner == "acacia-material")),
        "optional post/material schemas must be hidden unless enabled"
    );

    // Enabling `acacia-post` surfaces its `#[zone_override]` schemas without hardcoding any type names.
    let post_crates = HashSet::from(["acacia-post".to_string()]);
    let with_post = ZoneSchemaCatalog::from_sources(&builtin, &[], &[], Some(&post_crates));
    assert!(
        with_post
            .entries
            .values()
            .any(|entry| entry.origin == ZoneSchemaOrigin::Builtin && entry.owner == "acacia-post"),
        "expected acacia-post schemas when enabled"
    );
    assert!(with_post.get("Material.SampleTint").is_none());

    // Verify native + managed discovery together, including diagnostic surfacing on corrupt managed JSON.
    let native_schema = SettingSchema {
        type_name: "Game.NativeWeather".to_string(),
        fields: vec![
            SettingField::new(
                "rain".into(),
                SettingValueKind::F32,
                SettingValue::F32(0.0),
                SettingBlend::Lerp,
                "Rain".into(),
                "%".into(),
                Some(SettingRange::new(Some(0.0), Some(1.0)).unwrap()),
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
        ],
    };
    let encoded_native = acacia_binary::binary_value::encode(
        &acacia_binary::to_value(acacia_zone::__private::SchemaBody::new(
            &native_schema,
            ZoneResolveMode::Ordered,
        ))
        .unwrap(),
    )
    .unwrap();
    let native_decl = ZoneSchemaDeclaration {
        owner: "game-native".to_string(),
        schema: encoded_native,
    };
    let managed_json = managed_manifest_json(&all_kinds_schema());
    let combined = ZoneSchemaCatalog::from_sources(
        &builtin,
        &[native_decl],
        &[
            ("good.json".to_string(), managed_json),
            ("bad.json".to_string(), "{not json".to_string()),
        ],
        None,
    );
    assert_eq!(
        combined.get("Game.NativeWeather").unwrap().origin,
        ZoneSchemaOrigin::NativeProject
    );
    assert_eq!(
        combined.get("Test.AllKinds").unwrap().origin,
        ZoneSchemaOrigin::ManagedProject
    );
    assert!(
        combined.diagnostics.iter().any(|diag| diag.contains("bad.json")),
        "expected parse diagnostic for malformed managed manifest"
    );
}

#[test]
fn all_eleven_value_kinds_validation_lossless_unknown_blocks_undo_and_cloning() {
    ensure_editor_registry_with(acacia_zone_editor::register);

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let mut state = EditorState::default();
    let (_info, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    // Publish one matching `acacia.node.nodeasset` and one real wrong-type `acacia.material.material`.
    let good_asset = publish_good_node_asset(&service, &mut state);
    let (_mat_rel, wrong_asset) = create_material_asset(&service, &mut state, "wrong", [1.0, 1.0, 1.0, 1.0]).unwrap();

    // Write managed schema with all 11 ZoneValueKinds to project's native scripts build dir.
    let scripts_dir = acacia_paths::editor_scripts_native_dir(&project_dir);
    std::fs::create_dir_all(&scripts_dir).unwrap();
    std::fs::write(
        scripts_dir.join("zone_schema_manifest.json"),
        managed_manifest_json(&all_kinds_schema()),
    )
    .unwrap();

    let catalog = ZoneSchemaCatalog::discover(Some(&project_dir));
    assert!(catalog.get("Test.AllKinds").is_some());

    // Start from a profile containing an unknown override block + comment.
    let initial_toml = r#"# Preserve header comment
type = "acacia.zone.zoneprofile"

# Preserve unresolved third-party block verbatim
[[overrides]]
type_name = "ThirdParty.OpaqueEffect"
fields = [{ name = "secret", overrides = true, value = [1, 2, 3] }]
"#;
    let mut doc = ZoneProfileDocument::parse(initial_toml, &catalog).unwrap();
    assert!(
        doc.diagnostics
            .iter()
            .any(|diag| diag.contains("ThirdParty.OpaqueEffect")),
        "expected unresolved type diagnostic"
    );

    assert!(doc.add_override_block("Test.AllKinds", &catalog).unwrap());
    assert!(matches!(
        doc.add_override_block("Test.AllKinds", &catalog),
        Err(ZoneProfileError::DuplicateOverrideType(_))
    ));

    // Edit all 11 ZoneValueKinds and flip overrides = true.
    let good_str = good_asset.to_string();
    let edits = [
        ("enabled", "true"),
        ("priority_bias", "-5"),
        ("sample_count", "16"),
        ("exposure", "2.25"),
        ("wind_2d", "3.0, -4.0"),
        ("gravity", "0.0, -4.5, 1.0"),
        ("vignette", "0.2, 0.3, 0.4, 0.8"),
        ("tint", "0.1, 0.2, 0.3, 1.0"),
        ("mode", "Hard"),
        ("curve_ref", good_str.as_str()),
        ("channel", "gameplay.sfx"),
    ];
    for (field, val) in edits {
        assert!(doc.set_field_override("Test.AllKinds", field, true, &catalog).unwrap());
        assert!(
            doc.set_field_value("Test.AllKinds", field, val, &catalog, Some(&project_dir))
                .unwrap()
        );
    }

    // Pre-write validation rejections across range, finiteness, enum, missing/wrong asset_type.
    assert!(
        doc.set_field_value("Test.AllKinds", "exposure", "99.0", &catalog, None)
            .is_err()
    );
    assert!(
        doc.set_field_value("Test.AllKinds", "exposure", "NaN", &catalog, None)
            .is_err()
    );
    assert!(
        doc.set_field_value("Test.AllKinds", "sample_count", "0", &catalog, None)
            .is_err()
    );
    assert!(
        doc.set_field_value("Test.AllKinds", "mode", "InvalidMode", &catalog, None)
            .is_err()
    );
    assert!(
        doc.set_field_value(
            "Test.AllKinds",
            "curve_ref",
            &wrong_asset.to_string(),
            &catalog,
            Some(&project_dir)
        )
        .is_err()
    );
    assert!(
        doc.set_field_value(
            "Test.AllKinds",
            "curve_ref",
            "99999999-9999-9999-9999-999999999999",
            &catalog,
            Some(&project_dir)
        )
        .is_err()
    );
    doc.set_field_value("Test.AllKinds", "curve_ref", "nil", &catalog, Some(&project_dir))
        .unwrap();
    assert_eq!(
        doc.blocks
            .iter()
            .find(|b| b.type_name == "Test.AllKinds")
            .unwrap()
            .fields
            .iter()
            .find(|f| f.name == "curve_ref")
            .unwrap()
            .value,
        SettingValue::AssetReference(AssetId::NIL)
    );

    // Unknown block & comments survive known-block edits losslessly.
    let serialized = doc.to_toml();
    assert!(serialized.contains("# Preserve header comment"));
    assert!(serialized.contains("type_name = \"ThirdParty.OpaqueEffect\""));
    assert!(serialized.contains("secret"));

    // Inspector fields render labels + units and surface unresolved-type diagnostic without crashing.
    let authored_file = project_dir.join("assets/zones/hero_authored.acaciadata");
    std::fs::create_dir_all(authored_file.parent().unwrap()).unwrap();
    std::fs::write(&authored_file, &serialized).unwrap();
    let rows = inspector_fields_with_providers(&project_dir, &authored_file, &[]);
    assert!(rows.iter().any(|row| row.name == "Exposure (EV)" && row.is_overridden));
    assert!(
        rows.iter()
            .any(|row| row.name.contains("Unresolved Type") && row.value.contains("ThirdParty.OpaqueEffect"))
    );

    // Removing the known block keeps the unknown block intact.
    assert!(doc.remove_override_block("Test.AllKinds", &catalog).unwrap());
    assert!(doc.to_toml().contains("ThirdParty.OpaqueEffect"));

    // Create + journaled edit + undo/redo + clone via ProjectImportService / EditorState.
    assert!(is_zone_profile_type(ZONE_PROFILE_TYPE_NAME));
    let (rel_path, asset_id) = create_zone_profile_asset(&service, &mut state, "boss_zone").unwrap();
    assert_eq!(rel_path, "assets/zones/boss_zone.acaciadata");
    let id_str = asset_id.to_string();

    let op1 =
        set_project_asset_field_journaled(&service, &mut state, &id_str, "zone.add_override", "Test.AllKinds").unwrap();
    let op2 = set_project_asset_field_journaled(
        &service,
        &mut state,
        &id_str,
        "zone.value:Test.AllKinds:exposure",
        "4.5",
    )
    .unwrap();
    let disk_path = project_dir.join(&rel_path);
    assert!(std::fs::read_to_string(&disk_path).unwrap().contains("4.5"));

    op2.undo(&service).unwrap();
    assert!(!std::fs::read_to_string(&disk_path).unwrap().contains("4.5"));
    op2.redo(&service).unwrap();
    assert!(std::fs::read_to_string(&disk_path).unwrap().contains("4.5"));
    drop((op1, op2));

    let (clone_rel, clone_id) = clone_zone_profile_asset(&service, &mut state, &id_str, "boss_clone").unwrap();
    let clone_path = project_dir.join(&clone_rel);
    assert_ne!(clone_id, asset_id);
    let _ = set_project_asset_field_journaled(
        &service,
        &mut state,
        &clone_id.to_string(),
        "zone.value:Test.AllKinds:exposure",
        "-1.5",
    )
    .unwrap();
    assert!(std::fs::read_to_string(&clone_path).unwrap().contains("-1.5"));
    assert!(std::fs::read_to_string(&disk_path).unwrap().contains("4.5"));

    service.shutdown().unwrap();

    // Open in full EditorSession to confirm duplicate Data/Hint row suppression + session undo/redo.
    let (mut session, _) = EditorSession::open_project(&project_dir, None).unwrap();
    assert_ne!(session.select_asset(&id_str).status, EditorCommandStatus::Failed);
    let snap = session.snapshot();
    assert!(
        !snap
            .inspector_fields
            .iter()
            .any(|row| row.group == "Data" && row.name == "Hint"),
        "data_inspector must suppress duplicate generic Hint row when claimed by acacia-zone-editor"
    );
    assert_ne!(
        session
            .set_asset_field(&id_str, "zone.value:Test.AllKinds:exposure", "6.25")
            .status,
        EditorCommandStatus::Failed
    );
    assert!(std::fs::read_to_string(&disk_path).unwrap().contains("6.25"));
    session.undo();
    assert!(std::fs::read_to_string(&disk_path).unwrap().contains("4.5"));
    session.redo();
    assert!(std::fs::read_to_string(&disk_path).unwrap().contains("6.25"));

    // Runtime `clone_profile` and `clone_runtime_profile` produce independent Arc instances.
    let decoded = ZoneProfileDocument::parse(&serialized, &catalog)
        .unwrap()
        .decode_profile(&catalog.registry)
        .unwrap();
    let cloned_doc_bytes = clone_profile_document_bytes(serialized.as_bytes(), &catalog).unwrap();
    assert_eq!(String::from_utf8(cloned_doc_bytes).unwrap(), serialized);

    let mut world = World::new();
    world.insert_resource(acacia_loader::AssetServer::new());
    acacia_zone::engine::install_zones(&mut world);
    let published = ZoneProfile::default();
    let rt_id = AssetId::new();
    let _ = acacia_zone::engine::publish_zone_profile(&published, &world, rt_id).unwrap();
    let runtime_copy = clone_runtime_profile(&world, rt_id).expect("published profile clones");
    let direct_copy = clone_profile(&decoded);
    assert_eq!(runtime_copy.type_names().count(), 0);
    assert!(direct_copy.type_names().any(|t| t == "Test.AllKinds"));
}
