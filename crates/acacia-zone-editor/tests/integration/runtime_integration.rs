//! Integration tests exercising `acacia-zone-editor/runtime` (`InspectionProvider`).

use acacia_core::AssetId;
use acacia_ecs::{GlobalTransform3D, Name, World};
use acacia_zone::{
    Zone3D, ZoneBlend, ZoneFieldBlock, ZoneFieldSchema, ZoneFieldValue, ZoneLayerMask, ZoneOverrideRegistry,
    ZoneProfile, ZoneResolveMode, ZoneSchema, ZoneShape3D, ZoneValue, ZoneValueKind, Zones,
};
use acacia_zone_editor::debugger::report::{ZONE_INSPECTION_DOMAIN, ZoneDebugQueryRequest, ZoneDebugSourceKind};
use glam::{Quat, Vec3};

#[test]
fn linked_inspection_registry_discovers_zone_domain() {
    let registry = acacia_inspection::InspectionRegistry::from_linked();
    assert!(registry.provider(ZONE_INSPECTION_DOMAIN).is_some());
}

#[test]
fn runtime_inspection_provider_captures_zone_debug_report_payload() {
    let registry = ZoneOverrideRegistry::new_authoring();
    let schema = ZoneSchema {
        type_name: "Test.RuntimeInspect".to_string(),
        resolve_mode: ZoneResolveMode::Normalized,
        fields: vec![
            ZoneFieldSchema::new(
                "weight".into(),
                ZoneValueKind::F32,
                ZoneFieldValue::F32(0.0),
                ZoneBlend::Lerp,
                "Weight".into(),
                String::new(),
                None,
                Vec::new(),
                None,
                None,
            )
            .unwrap(),
        ],
    };
    let reg = registry.begin_registration("test-runtime").unwrap();
    let binding = reg.register_schema(schema).unwrap();
    reg.commit().unwrap();

    let mut world = World::new();
    world.insert_resource(acacia_loader::AssetServer::new());
    world.register_component::<Name>("Name");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.insert_resource(registry);
    Zones::install(&mut world);

    let profile_id: AssetId = "cccccccc-cccc-cccc-cccc-cccccccccccc".parse().unwrap();
    let mut block = ZoneFieldBlock::new(&binding).unwrap();
    block.set("weight", ZoneValue::set(ZoneFieldValue::F32(0.75))).unwrap();
    let handle = ZoneProfile::new()
        .with(&binding, block)
        .unwrap()
        .publish(&world, profile_id)
        .unwrap();

    let ent = world.spawn();
    world.add_component(ent, Name("RuntimeZone".to_string()));
    world.add_component(
        ent,
        GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        ent,
        Zone3D {
            shape: ZoneShape3D::Global,
            priority: 1,
            blend_distance: 0.0,
            weight: 1.0,
            layers: ZoneLayerMask::ALL.value(),
            profile: handle,
        },
    );
    Zones::prepare(&mut world);

    let insp_registry = acacia_inspection::InspectionRegistry::from_linked();
    let provider = insp_registry
        .provider(ZONE_INSPECTION_DOMAIN)
        .expect("acacia.zone provider");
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
