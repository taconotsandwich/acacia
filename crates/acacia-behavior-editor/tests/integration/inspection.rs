use std::path::Path;

use acacia_behavior::inspection::{
    BEHAVIOR_COMMAND_PAYLOAD, BEHAVIOR_INSPECTION_DOMAIN, BEHAVIOR_RECORD_PAYLOAD, BehaviorCommand, BehaviorRecord,
};
use acacia_behavior::{
    AbortPolicy, BehaviorGraph, BehaviorInstance, BehaviorOwner, BehaviorPlugin, BehaviorRuntimeSet, BehaviorVm,
    BtNodeKind, ParallelPolicy,
};
use acacia_binary::typed_payload;
use acacia_ecs::World;
use acacia_editor_play::PlayModeBackend;
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_inspection::{InspectionRegistry, InspectionRequest, InspectionTransport, InspectionUnavailable};

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}

fn leaf_graph() -> BehaviorGraph {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&0_u16.to_le_bytes());
    bytes.push(0);
    write_string(&mut bytes, "Root");
    bytes.extend_from_slice(&1_u32.to_le_bytes());
    write_string(&mut bytes, "Root");
    bytes.push(1);
    bytes.push(BtNodeKind::Condition as u8);
    bytes.push(1);
    write_string(&mut bytes, "Ready");
    bytes.push(ParallelPolicy::RequireOne as u8);
    bytes.push(AbortPolicy::None as u8);
    bytes.extend_from_slice(&(-1_i32).to_le_bytes());
    bytes.extend_from_slice(&0_f32.to_le_bytes());
    bytes.push(0);
    bytes.extend_from_slice(&0_u32.to_le_bytes());
    BehaviorGraph::from_runtime_bytes(&bytes).expect("valid behavior graph")
}

#[test]
fn the_image_links_its_package_inspection_provider() {
    let _ = acacia_behavior::inspection::behavior_inspection_provider();
    let registry = InspectionRegistry::from_linked();
    let mut world = World::new();
    let entity = world.spawn();
    world.assign_id(entity);

    let provider = registry
        .provider(BEHAVIOR_INSPECTION_DOMAIN)
        .expect("behavior inspection provider must register into linked providers");
    assert_eq!(provider.capture(&world, &[]), Ok(Vec::new()));
}

#[test]
fn editor_play_consumes_runtime_behavior_provider_through_transport_port() {
    initialize_editor_registry();
    let _ = acacia_behavior::inspection::behavior_inspection_provider();
    let mut backend = RuntimePlayBackend::new(&[]).with_linked_inspection_providers();
    backend
        .enter(&minimal_world(), Path::new("."))
        .expect("enter play session");

    let play_session = backend.play_session_mut().expect("active play session");
    play_session.app_mut().add_plugin(BehaviorPlugin);
    let entity = play_session.world_mut().spawn();
    let entity_id = play_session.world_mut().assign_id(entity);
    let mut brains = BehaviorRuntimeSet::default();
    let instance = brains.insert(BehaviorInstance::new(
        BehaviorOwner::new(entity, 1, 0),
        BehaviorVm::new(leaf_graph()),
    ));
    play_session.world_mut().add_component(entity, brains);

    let session_id = InspectionTransport::session(&backend).expect("active inspection session");
    let snapshot = InspectionTransport::capture(
        &mut backend,
        InspectionRequest {
            session: session_id,
            domain: BEHAVIOR_INSPECTION_DOMAIN.to_owned(),
            query: Vec::new(),
        },
    )
    .expect("capture behavior through InspectionTransport");
    assert_eq!(snapshot.session, session_id);
    let brain = snapshot
        .records
        .iter()
        .find_map(
            |record| match typed_payload::decode(BEHAVIOR_RECORD_PAYLOAD, &record.payload) {
                Ok(BehaviorRecord::Brain { conditions, .. }) => Some(conditions),
                _ => None,
            },
        )
        .expect("brain record decodes");
    assert_eq!(brain[0].forced, None);

    let command = typed_payload::encode(
        BEHAVIOR_COMMAND_PAYLOAD,
        &BehaviorCommand::ForceCondition {
            entity: entity_id.to_string(),
            instance: instance.to_bits(),
            revision: None,
            leaf: brain[0].leaf,
            value: Some(true),
        },
    )
    .expect("command encodes");
    let updated = InspectionTransport::command(
        &mut backend,
        InspectionRequest {
            session: session_id,
            domain: BEHAVIOR_INSPECTION_DOMAIN.to_owned(),
            query: command,
        },
    )
    .expect("command behavior through InspectionTransport");
    let forced = updated
        .records
        .iter()
        .find_map(
            |record| match typed_payload::decode(BEHAVIOR_RECORD_PAYLOAD, &record.payload) {
                Ok(BehaviorRecord::Brain { conditions, .. }) => Some(conditions[0].forced),
                _ => None,
            },
        )
        .expect("updated brain decodes");
    assert_eq!(forced, Some(true));

    let stale = InspectionTransport::capture(
        &mut backend,
        InspectionRequest {
            session: acacia_inspection::PlaySessionId::fresh(),
            domain: BEHAVIOR_INSPECTION_DOMAIN.to_owned(),
            query: Vec::new(),
        },
    );
    assert!(matches!(stale, Err(InspectionUnavailable::StaleSession { .. })));

    backend.exit().expect("exit play session");
}

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_behavior_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
