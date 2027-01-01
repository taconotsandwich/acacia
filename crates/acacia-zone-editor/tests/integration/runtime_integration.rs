//! Integration tests exercising `acacia-zone-editor/runtime` (`InspectionProvider`).

use acacia_core::{
    AssetId, Quaternion, SettingBlend, SettingBlock, SettingField, SettingOverride, SettingSchema, SettingValue,
    SettingValueKind, Vector3,
};
use acacia_ecs::{Name, World, WorldTransform3D};
use acacia_inspection::InspectionProvider;
use acacia_zone::engine::{insert_zone_override, install_zones, prepare_zones};
use acacia_zone::{Zone3D, ZoneLayerMask, ZoneProfile, ZoneResolveMode, ZoneShape3D};
use acacia_zone_editor::debugger::report::{ZONE_INSPECTION_DOMAIN, ZoneDebugQueryRequest, ZoneDebugSourceKind};
use acacia_zone_editor::runtime::ZoneInspectionProvider;

#[test]
fn the_zone_provider_serves_the_zone_domain() {
    assert_eq!(ZoneInspectionProvider.domain(), ZONE_INSPECTION_DOMAIN);
}

#[test]
fn runtime_inspection_provider_captures_zone_debug_report_payload() {
    let registry = acacia_zone::engine::authoring_zone_registry();
    let schema = SettingSchema {
        type_name: "Test.RuntimeInspect".to_string(),
        fields: vec![
            SettingField::new(
                "weight".into(),
                SettingValueKind::F32,
                SettingValue::F32(0.0),
                SettingBlend::Lerp,
                "Weight".into(),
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
    let reg = acacia_zone::engine::begin_zone_registration(&registry, "test-runtime").unwrap();
    let binding = reg.register_schema(schema, ZoneResolveMode::Normalized).unwrap();
    reg.commit().unwrap();

    let mut world = World::new();
    world.insert_resource(acacia_loader::AssetServer::new());
    world.register_component::<Name>("Name");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.insert_resource(registry);
    install_zones(&mut world);

    let profile_id: AssetId = "cccccccc-cccc-cccc-cccc-cccccccccccc".parse().unwrap();
    let mut block = SettingBlock::try_from(&binding).unwrap();
    block
        .set("weight", SettingOverride::set(SettingValue::F32(0.75)))
        .unwrap();
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, &binding, block).unwrap();
    let handle = acacia_zone::engine::publish_zone_profile(&profile, &world, profile_id).unwrap();

    let ent = world.spawn();
    world.add_component(ent, Name("RuntimeZone".to_string()));
    world.add_component(
        ent,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::ZERO)
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    world.add_component(
        ent,
        Zone3D::default()
            .with_shape(ZoneShape3D::Global)
            .unwrap()
            .with_priority(1)
            .with_blend_distance(0.0)
            .unwrap()
            .with_weight(1.0)
            .unwrap()
            .with_layers(ZoneLayerMask::ALL)
            .with_profile(handle),
    );
    prepare_zones(&mut world);

    let provider = ZoneInspectionProvider;
    let query_bytes = serde_json::to_vec(&ZoneDebugQueryRequest {
        type_filter: Some("Test.RuntimeInspect".to_string()),
        ..Default::default()
    })
    .unwrap();
    let records = provider.capture(&world, &query_bytes).unwrap();
    assert_eq!(records.len(), 1);
    let captured: acacia_zone_editor::debugger::report::ZoneQueryDebugReport =
        serde_json::from_slice(&records[0].payload).unwrap();
    assert_eq!(captured.source_kind, ZoneDebugSourceKind::RuntimePlay);
    assert_eq!(captured.zone_count_3d, 1);
    assert_eq!(captured.types.len(), 1);
}
