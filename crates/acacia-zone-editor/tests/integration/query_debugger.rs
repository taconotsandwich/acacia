//! Tests verifying runtime `ZoneInspectionProvider` capture, exact `ZoneQuery` resolution
//! parity, anchor resolution, and `SessionFallback` evaluation from authored `EditorState`.

use acacia_core::{
    AssetId, Quaternion, SettingBlend, SettingBlock, SettingField, SettingOverride, SettingSchema, SettingValue,
    SettingValueKind, Vector3,
};
use acacia_ecs::{Name, World, WorldTransform2D, WorldTransform3D};
use acacia_editor::project::open_project_into_state;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorState, Node, NodeDimension};
use acacia_node::TransformData2D;
use acacia_zone::engine::{insert_zone_override, install_zones, prepare_zones, query_zones_3d};
use acacia_zone::{
    Zone2D, Zone3D, ZoneLayerMask, ZoneOverrideRegistry, ZoneProfile, ZoneResolveMode, ZoneShape2D, ZoneShape3D,
    ZoneType,
};
use acacia_zone_editor::debugger::report::{
    ZONE_INSPECTION_DOMAIN, ZoneAnchorReport, ZoneDebugDimension, ZoneDebugQueryRequest, ZoneDebugSourceKind,
    build_zone_debug_report_with_anchors, entity_bits,
};
use acacia_zone_editor::debugger::session::evaluate_session_state;
use glam::{Quat, Vec2, Vec3};

fn register_weather_schema(registry: &ZoneOverrideRegistry) -> ZoneType<SettingBlock> {
    let schema = SettingSchema {
        type_name: "Test.Weather".to_string(),
        fields: vec![
            SettingField::new(
                "density".into(),
                SettingValueKind::F32,
                SettingValue::F32(0.1),
                SettingBlend::Lerp,
                "Fog Density".into(),
                "1/m".into(),
                None,
                Vec::new(),
                None,
                None,
                Vec::new(),
            )
            .unwrap(),
            SettingField::new(
                "sky_tint".into(),
                SettingValueKind::Vec3,
                SettingValue::Vec3(acacia_core::Vector3::new(0.2, 0.2, 0.2)),
                SettingBlend::Lerp,
                "Sky Tint".into(),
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
    let reg = acacia_zone::engine::begin_zone_registration(registry, "test-weather").unwrap();
    let binding = reg.register_schema(schema, ZoneResolveMode::Normalized).unwrap();
    reg.commit().unwrap();
    binding
}

#[test]
fn runtime_zone_debug_report_matches_exact_zone_query_and_layer_filtering() {
    let registry = acacia_zone::engine::authoring_zone_registry();
    let binding = register_weather_schema(&registry);

    let mut world = World::new();
    world.insert_resource(acacia_loader::AssetServer::new());
    world.register_component::<Name>("Name");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.insert_resource(registry);
    install_zones(&mut world);

    // Publish two ZoneProfiles: global base override and local high-weight override on layer 1.
    let global_id: AssetId = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa".parse().unwrap();
    let mut global_block = SettingBlock::try_from(&binding).unwrap();
    global_block
        .set("density", SettingOverride::set(SettingValue::F32(0.3)))
        .unwrap();
    global_block
        .set(
            "sky_tint",
            SettingOverride::set(SettingValue::Vec3(acacia_core::Vector3::new(0.4, 0.5, 0.6))),
        )
        .unwrap();
    let mut global_profile = ZoneProfile::default();
    insert_zone_override(&mut global_profile, &binding, global_block).unwrap();
    let global_handle = acacia_zone::engine::publish_zone_profile(&global_profile, &world, global_id).unwrap();

    let local_id: AssetId = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb".parse().unwrap();
    let mut local_block = SettingBlock::try_from(&binding).unwrap();
    local_block
        .set("density", SettingOverride::set(SettingValue::F32(0.9)))
        .unwrap();
    let mut local_profile = ZoneProfile::default();
    insert_zone_override(&mut local_profile, &binding, local_block).unwrap();
    let local_handle = acacia_zone::engine::publish_zone_profile(&local_profile, &world, local_id).unwrap();

    // Global 3D zone (priority 0, layers all).
    let global_ent = world.spawn();
    world.add_component(global_ent, Name("GlobalWeather".to_string()));
    world.add_component(global_ent, WorldTransform3D::identity());
    world.add_component(
        global_ent,
        Zone3D::default()
            .with_shape(ZoneShape3D::Global)
            .unwrap()
            .with_priority(0)
            .with_blend_distance(0.0)
            .unwrap()
            .with_weight(1.0)
            .unwrap()
            .with_layers(ZoneLayerMask::ALL)
            .with_profile(global_handle),
    );

    // Local box on layer bit 1 (0x2), half-contained at origin (priority 10, weight 1.0).
    let local_ent = world.spawn();
    world.add_component(local_ent, Name("LocalMist".to_string()));
    world.add_component(
        local_ent,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::ZERO)
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    world.add_component(
        local_ent,
        Zone3D::default()
            .with_shape(ZoneShape3D::cuboid(Vector3::splat(4.0)))
            .unwrap()
            .with_priority(10)
            .with_blend_distance(2.0)
            .unwrap()
            .with_weight(1.0)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1 << 1))
            .with_profile(local_handle.clone()),
    );

    // Build Zones snapshots from World.
    prepare_zones(&mut world);
    let _ = acacia_zone::engine::snapshot_3d(&world);

    // Query inside both (layer 0x2) at origin.
    let anchor = ZoneAnchorReport {
        entity_bits: entity_bits(local_ent),
        entity_name: "CameraAnchor".to_string(),
        component: "Camera3D".to_string(),
        dimension: ZoneDebugDimension::ThreeD,
        position: [0.0, 0.0, 0.0],
        layers: 1 << 1,
        anchor_target: Some("TargetNode".to_string()),
    };
    let req = ZoneDebugQueryRequest {
        dimension: Some(ZoneDebugDimension::ThreeD),
        point: None, // Should pick selected anchor's position [0, 0, 0] and layer mask.
        layers: None,
        anchor_index: Some(0),
        type_filter: Some("Test.Weather".to_string()),
    };

    let report = build_zone_debug_report_with_anchors(&world, &req, ZoneDebugSourceKind::RuntimePlay, vec![anchor]);
    assert_eq!(report.dimension, ZoneDebugDimension::ThreeD);
    assert_eq!(report.point, [0.0, 0.0, 0.0]);
    assert_eq!(report.layers, 1 << 1);
    assert_eq!(report.zone_count_3d, 2);
    assert_eq!(report.types.len(), 1);

    let weather = &report.types[0];
    assert_eq!(weather.contributions.len(), 2);
    assert!(
        weather
            .contributions
            .iter()
            .any(|c| c.source_name == "LocalMist" && c.priority == 10)
    );
    assert!(
        weather
            .contributions
            .iter()
            .any(|c| c.source_name == "GlobalWeather" && c.is_global)
    );

    // Compare directly against query_zones_3d + resolve::<SettingBlock>.
    let direct_query = query_zones_3d(&world, Vec3::ZERO, ZoneLayerMask::new(1 << 1)).unwrap();
    let resolved_direct = direct_query
        .resolve(&binding, SettingBlock::try_from(&binding).unwrap(), None)
        .unwrap();
    let expected_density = match resolved_direct.get("density").unwrap().value {
        SettingValue::F32(v) => v,
        other => panic!("expected f32 density, got {other:?}"),
    };
    let reported_density = weather.resolved_fields.iter().find(|f| f.name == "density").unwrap();
    assert!(
        (reported_density.value_display.parse::<f32>().unwrap() - expected_density).abs() < 1e-3,
        "report value {} != query resolve {}",
        reported_density.value_display,
        expected_density
    );

    // Layer mask filtering: querying bit 0 only leaves only `GlobalWeather` with `layer_matched == true`.
    let req_layer0 = ZoneDebugQueryRequest {
        dimension: Some(ZoneDebugDimension::ThreeD),
        point: Some([0.0, 0.0, 0.0]),
        layers: Some(1),
        anchor_index: None,
        type_filter: Some("Test.Weather".to_string()),
    };
    let report_layer0 =
        build_zone_debug_report_with_anchors(&world, &req_layer0, ZoneDebugSourceKind::RuntimePlay, Vec::new());
    let contribs0 = &report_layer0.types[0].contributions;
    assert_eq!(
        contribs0.iter().filter(|c| c.layer_matched).count(),
        1,
        "only GlobalWeather matches layer bit 0"
    );

    // Verify 2D snapshot works cleanly as well.
    let z2 = world.spawn();
    world.add_component(z2, Name("Area2D".to_string()));
    world.add_component(z2, WorldTransform2D::identity());
    world.add_component(
        z2,
        Zone2D::default()
            .with_shape(ZoneShape2D::circle(5.0))
            .unwrap()
            .with_priority(1)
            .with_blend_distance(1.0)
            .unwrap()
            .with_weight(1.0)
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1))
            .with_profile(local_handle),
    );
    prepare_zones(&mut world);
    let _ = acacia_zone::engine::snapshot_2d(&world);
    let req_2d = ZoneDebugQueryRequest {
        dimension: Some(ZoneDebugDimension::TwoD),
        point: Some([1.0, 0.0, 0.0]),
        layers: Some(1),
        anchor_index: None,
        type_filter: Some("Test.Weather".to_string()),
    };
    let rep_2d = build_zone_debug_report_with_anchors(&world, &req_2d, ZoneDebugSourceKind::RuntimePlay, Vec::new());
    assert_eq!(rep_2d.dimension, ZoneDebugDimension::TwoD);
    assert_eq!(rep_2d.zone_count_2d, 1);

    let _ = (Quat::IDENTITY, Vec2::ZERO, ZONE_INSPECTION_DOMAIN);
}

#[test]
fn session_fallback_evaluates_authored_editor_state_and_acaciadata_profiles() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    // Register managed schema matching Test.SessionTint and publish `.acaciadata` profile on disk.
    let dir = acacia_paths::editor_scripts_native_dir(&project_dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("zone_schema_manifest.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "schemaVersion": acacia_scripting_core::zone_schema_records::MANAGED_ZONE_MANIFEST_SCHEMA,
            "schemas": [{
                "typeName": "Test.SessionTint",
                "resolveMode": "Normalized",
                "fields": [{
                    "name": "intensity",
                    "valueKind": "F32",
                    "blend": "Lerp",
                    "label": "Intensity",
                    "units": "",
                    "range": null,
                    "enumValues": [],
                    "assetType": null,
                    "nameScope": null
                }]
            }]
        }))
        .unwrap(),
    )
    .unwrap();

    let profile_path = project_dir.join("assets/zones/tint_zone.acaciadata");
    std::fs::create_dir_all(profile_path.parent().unwrap()).unwrap();
    std::fs::write(
        &profile_path,
        r#"type = "acacia.zone.zoneprofile"

[[overrides]]
type_name = "Test.SessionTint"
fields = [{ name = "intensity", overrides = true, value = 2.5 }]
"#,
    )
    .unwrap();
    assert!(session.register_asset("assets/zones/tint_zone.acaciadata").is_success());
    let profile_id = session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.path == "assets/zones/tint_zone.acaciadata")
        .unwrap()
        .id
        .clone();
    drop(session);

    let mut state = EditorState::default();
    let (_info, service) = open_project_into_state(&mut state, &project_dir, None).unwrap();

    let mut zone_node = Node::new("zone-2d-node", "Tint Zone");
    zone_node.dimension = NodeDimension::D2;
    zone_node.transform_2d = Some(TransformData2D {
        position: [10.0, 0.0],
        rotation: 0.0,
        scale: [1.0, 1.0],
    });
    zone_node.components.insert(
        "Zone2D".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("Shape".to_string(), acacia_binary::Value::String("Circle".into())),
            ("Radius".to_string(), acacia_binary::Value::Float(5.0)),
            ("BlendDistance".to_string(), acacia_binary::Value::Float(0.0)),
            ("Weight".to_string(), acacia_binary::Value::Float(1.0)),
            ("Priority".to_string(), acacia_binary::Value::Integer(5)),
            ("Layers".to_string(), acacia_binary::Value::Integer(1)),
            ("Profile".to_string(), acacia_binary::Value::String(profile_id)),
        ])),
    );
    state.set_nodes(vec![zone_node]);

    let req = ZoneDebugQueryRequest {
        dimension: Some(ZoneDebugDimension::TwoD),
        point: Some([10.0, 0.0, 0.0]),
        layers: Some(1),
        anchor_index: None,
        type_filter: Some("Test.SessionTint".to_string()),
    };
    let report = evaluate_session_state(&state, &req);
    assert_eq!(report.source_kind, ZoneDebugSourceKind::SessionFallback);
    assert_eq!(report.zone_count_2d, 1);
    let tint = &report.types[0];
    let val = tint.resolved_fields.iter().find(|f| f.name == "intensity").unwrap();
    let parsed_val: f32 = val.value_display.parse().expect("numeric intensity");
    assert!((parsed_val - 2.5).abs() < 1e-3, "got {}", val.value_display);
    assert!(val.overrides);

    service.shutdown().unwrap();
}

#[test]
fn discover_world_anchors_and_session_fallback_refuse_a_three_element_rect_size() {
    use acacia_api_desc::{FieldAttribute, FieldType};
    use acacia_node::NodeComponentRegistry;
    use acacia_zone_editor::debugger::report::discover_world_anchors;

    #[derive(serde::Serialize, serde::Deserialize)]
    struct AnchorComp {
        zone_layers: u32,
    }
    impl acacia_ecs::Component for AnchorComp {
        const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

        fn name() -> &'static str {
            "CameraAnchor"
        }
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    struct DummyZone2D {
        zone_layers: u32,
    }
    impl acacia_ecs::Component for DummyZone2D {
        const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

        fn name() -> &'static str {
            "Zone2D"
        }
    }

    crate::initialize_editor_registry();
    let mut world = World::new();
    world.register_component::<Name>("Name");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<DummyZone2D>("Zone2D");
    world.register_component::<AnchorComp>("CameraAnchor");
    let mut node_registry = NodeComponentRegistry::new();
    let mut layers_field = acacia_api_desc::field_descriptor!("zone_layers", "Zone Layers", FieldType::U32);
    layers_field.attributes.push(FieldAttribute::marker("ZoneLayers"));
    node_registry.register_with_fields::<DummyZone2D>("Zone2D", vec![layers_field.clone()]);
    node_registry.register_with_fields::<AnchorComp>("CameraAnchor", vec![layers_field]);
    world.insert_resource(node_registry);

    let zone_ent = world.spawn();
    world.add_component(zone_ent, DummyZone2D { zone_layers: 0x1 });
    let cam = world.spawn();
    world.add_component(cam, Name("MainCam".to_string()));
    world.add_component(
        cam,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(1.0, 2.0, 3.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    world.add_component(cam, AnchorComp { zone_layers: 0x5 });

    let anchors = discover_world_anchors(&world);
    assert_eq!(anchors.len(), 1);
    assert_eq!(anchors[0].component, "CameraAnchor");
    assert_eq!(anchors[0].layers, 0x5);
    assert_eq!(anchors[0].position, [1.0, 2.0, 3.0]);

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("rect-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let dir = acacia_paths::editor_scripts_native_dir(&project_dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("zone_schema_manifest.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "schemaVersion": acacia_scripting_core::zone_schema_records::MANAGED_ZONE_MANIFEST_SCHEMA,
            "schemas": [{
                "typeName": "Test.RectDensity",
                "resolveMode": "Normalized",
                "fields": [{
                    "name": "density",
                    "valueKind": "F32",
                    "blend": "Lerp",
                    "label": "Density",
                    "units": "",
                    "range": null,
                    "enumValues": [],
                    "assetType": null,
                    "nameScope": null
                }]
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    let profile_path = project_dir.join("assets/zones/rect_zone.acaciadata");
    std::fs::create_dir_all(profile_path.parent().unwrap()).unwrap();
    std::fs::write(
        &profile_path,
        r#"type = "acacia.zone.zoneprofile"

[[overrides]]
type_name = "Test.RectDensity"
fields = [{ name = "density", overrides = true, value = 4.0 }]
"#,
    )
    .unwrap();
    assert!(session.register_asset("assets/zones/rect_zone.acaciadata").is_success());
    let profile_id = session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.path == "assets/zones/rect_zone.acaciadata")
        .unwrap()
        .id
        .clone();
    drop(session);

    let mut state = EditorState::default();
    let (_info, service) = open_project_into_state(&mut state, &project_dir, None).unwrap();
    let mut zone_node = Node::new("rect-2d", "Rect Zone");
    zone_node.dimension = NodeDimension::D2;
    zone_node.transform_2d = Some(TransformData2D {
        position: [0.0, 0.0],
        rotation: 0.0,
        scale: [1.0, 1.0],
    });
    zone_node.components.insert(
        "Zone2D".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("Shape".to_string(), acacia_binary::Value::String("Rect".into())),
            (
                "Size".to_string(),
                acacia_binary::Value::Array(vec![acacia_binary::Value::Float(6.0), acacia_binary::Value::Float(4.0)]),
            ),
            ("BlendDistance".to_string(), acacia_binary::Value::Float(0.0)),
            ("Weight".to_string(), acacia_binary::Value::Float(1.0)),
            ("Priority".to_string(), acacia_binary::Value::Integer(1)),
            ("Layers".to_string(), acacia_binary::Value::Integer(1)),
            ("Profile".to_string(), acacia_binary::Value::String(profile_id)),
        ])),
    );
    state.set_nodes(vec![zone_node.clone()]);

    let inside = evaluate_session_state(
        &state,
        &ZoneDebugQueryRequest {
            dimension: Some(ZoneDebugDimension::TwoD),
            point: Some([2.5, 1.5, 0.0]),
            layers: Some(1),
            anchor_index: None,
            type_filter: Some("Test.RectDensity".to_string()),
        },
    );
    assert_eq!(inside.types[0].contributions[0].factor, 1.0);

    let outside = evaluate_session_state(
        &state,
        &ZoneDebugQueryRequest {
            dimension: Some(ZoneDebugDimension::TwoD),
            point: Some([5.0, 0.0, 0.0]),
            layers: Some(1),
            anchor_index: None,
            type_filter: Some("Test.RectDensity".to_string()),
        },
    );
    assert_eq!(outside.types[0].contributions[0].factor, 0.0);

    let zone = zone_node.components.get_mut("Zone2D").unwrap();
    zone.as_table_mut().unwrap().insert(
        "Size".to_string(),
        acacia_binary::Value::Array(vec![acacia_binary::Value::Float(6.0); 3]),
    );
    state.set_nodes(vec![zone_node]);
    let refused = evaluate_session_state(
        &state,
        &ZoneDebugQueryRequest {
            dimension: Some(ZoneDebugDimension::TwoD),
            point: Some([0.0, 0.0, 0.0]),
            layers: Some(1),
            anchor_index: None,
            type_filter: Some("Test.RectDensity".to_string()),
        },
    );
    assert!(refused.types.iter().all(|report| report.contributions.is_empty()));
    assert!(
        refused.diagnostics.iter().any(|text| text.contains("Rect Zone")),
        "{:?}",
        refused.diagnostics
    );

    service.shutdown().unwrap();
}

#[test]
fn negative_zero_blend_distance_is_a_hard_edge() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("neg-zero-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    let dir = acacia_paths::editor_scripts_native_dir(&project_dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("zone_schema_manifest.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "schemaVersion": acacia_scripting_core::zone_schema_records::MANAGED_ZONE_MANIFEST_SCHEMA,
            "schemas": [{
                "typeName": "Test.HardEdgeDensity",
                "resolveMode": "Normalized",
                "fields": [{
                    "name": "density",
                    "valueKind": "F32",
                    "blend": "Lerp",
                    "label": "Density",
                    "units": "",
                    "range": null,
                    "enumValues": [],
                    "assetType": null,
                    "nameScope": null
                }]
            }]
        }))
        .unwrap(),
    )
    .unwrap();

    let profile_path = project_dir.join("assets/zones/hard_edge.acaciadata");
    std::fs::create_dir_all(profile_path.parent().unwrap()).unwrap();
    std::fs::write(
        &profile_path,
        r#"type = "acacia.zone.zoneprofile"

[[overrides]]
type_name = "Test.HardEdgeDensity"
fields = [{ name = "density", overrides = true, value = 2.0 }]
"#,
    )
    .unwrap();
    assert!(session.register_asset("assets/zones/hard_edge.acaciadata").is_success());
    let profile_id = session
        .snapshot()
        .assets
        .iter()
        .find(|a| a.path == "assets/zones/hard_edge.acaciadata")
        .unwrap()
        .id
        .clone();
    drop(session);

    let mut state = EditorState::default();
    let (_info, service) = open_project_into_state(&mut state, &project_dir, None).unwrap();

    let mut zone_2d = Node::new("neg-zero-2d", "NegZero 2D");
    zone_2d.dimension = NodeDimension::D2;
    zone_2d.transform_2d = Some(TransformData2D {
        position: [0.0, 0.0],
        rotation: 0.0,
        scale: [1.0, 1.0],
    });
    zone_2d.components.insert(
        "Zone2D".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("Shape".to_string(), acacia_binary::Value::String("Circle".into())),
            ("Radius".to_string(), acacia_binary::Value::Float(2.0)),
            ("BlendDistance".to_string(), acacia_binary::Value::Float(-0.0)),
            ("Weight".to_string(), acacia_binary::Value::Float(0.75)),
            ("Priority".to_string(), acacia_binary::Value::Integer(1)),
            ("Layers".to_string(), acacia_binary::Value::Integer(1)),
            ("Profile".to_string(), acacia_binary::Value::String(profile_id.clone())),
        ])),
    );

    let mut zone_3d = Node::new("neg-zero-3d", "NegZero 3D");
    zone_3d.dimension = NodeDimension::D3;
    zone_3d.components.insert(
        "Zone3D".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([
            ("Shape".to_string(), acacia_binary::Value::String("Sphere".into())),
            ("Radius".to_string(), acacia_binary::Value::Float(2.0)),
            ("BlendDistance".to_string(), acacia_binary::Value::Float(-0.0)),
            ("Weight".to_string(), acacia_binary::Value::Float(0.75)),
            ("Priority".to_string(), acacia_binary::Value::Integer(1)),
            ("Layers".to_string(), acacia_binary::Value::Integer(1)),
            ("Profile".to_string(), acacia_binary::Value::String(profile_id)),
        ])),
    );
    state.set_nodes(vec![zone_2d, zone_3d]);

    let req = |dimension, point| ZoneDebugQueryRequest {
        dimension: Some(dimension),
        point: Some(point),
        layers: Some(1),
        anchor_index: None,
        type_filter: Some("Test.HardEdgeDensity".to_string()),
    };

    let inside_2d = evaluate_session_state(&state, &req(ZoneDebugDimension::TwoD, [0.0, 0.0, 0.0]));
    assert_eq!(inside_2d.zone_count_2d, 1);
    assert_eq!(inside_2d.types[0].contributions[0].factor, 0.75);

    let outside_2d = evaluate_session_state(&state, &req(ZoneDebugDimension::TwoD, [5.0, 0.0, 0.0]));
    assert_eq!(outside_2d.zone_count_2d, 1);
    assert_eq!(outside_2d.types[0].contributions[0].factor, 0.0);

    let inside_3d = evaluate_session_state(&state, &req(ZoneDebugDimension::ThreeD, [0.0, 0.0, 0.0]));
    assert_eq!(inside_3d.zone_count_3d, 1);
    assert_eq!(inside_3d.types[0].contributions[0].factor, 0.75);

    let outside_3d = evaluate_session_state(&state, &req(ZoneDebugDimension::ThreeD, [5.0, 0.0, 0.0]));
    assert_eq!(outside_3d.zone_count_3d, 1);
    assert_eq!(outside_3d.types[0].contributions[0].factor, 0.0);

    service.shutdown().unwrap();
}
