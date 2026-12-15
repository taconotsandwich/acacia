use acacia_app::App;
use acacia_binary::typed_payload;
use acacia_ecs::World;
use acacia_inspection::{InspectionProvider, InspectionRegistry};

use super::{
    BEHAVIOR_COMMAND_PAYLOAD, BEHAVIOR_INSPECTION_DOMAIN, BEHAVIOR_RECORD_PAYLOAD, BehaviorCommand,
    BehaviorInspectionProvider, BehaviorRecord,
};
use crate::{
    AbortPolicy, BehaviorGraph, BehaviorInstance, BehaviorOwner, BehaviorPlugin, BehaviorRuntimeSet, BtNodeKind,
    ParallelPolicy,
};

fn write_string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
}

fn leaf_graph_with_source(graph_id: u128, revision: u64, region_id: u128, node_id: u128) -> Vec<u8> {
    let mut bytes = b"ACBG".to_vec();
    bytes.extend_from_slice(&crate::BEHAVIOR_GRAPH_VERSION.to_le_bytes());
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

    let mut source = Vec::new();
    source.extend_from_slice(&graph_id.to_be_bytes());
    source.extend_from_slice(&revision.to_le_bytes());
    source.extend_from_slice(&1_u32.to_le_bytes());
    source.extend_from_slice(&region_id.to_be_bytes());
    source.extend_from_slice(&1_u32.to_le_bytes());
    source.extend_from_slice(&node_id.to_be_bytes());
    bytes.extend_from_slice(&(source.len() as u32).to_le_bytes());
    bytes.extend(source);
    bytes
}

#[test]
fn a_world_without_brains_has_nothing_to_report() {
    let mut world = World::new();
    let entity = world.spawn();
    world.assign_id(entity);

    assert_eq!(BehaviorInspectionProvider.capture(&world, &[]).unwrap(), Vec::new());
}

#[test]
fn registered_provider_captures_typed_records_and_executes_force_condition_commands() {
    let mut app = App::new();
    app.add_plugin(BehaviorPlugin);
    let registry = InspectionRegistry::from_world(&app.world);
    let provider = registry
        .provider(BEHAVIOR_INSPECTION_DOMAIN)
        .expect("BehaviorPlugin must register the behavior inspection provider");

    let graph_id = 0x1122_3344_5566_7788_99aa_bbcc_ddee_ff00_u128;
    let revision = 42_u64;
    let node_id = 0xaaaa_bbbb_cccc_dddd_eeee_ffff_0000_1111_u128;
    let bytes = leaf_graph_with_source(graph_id, revision, 0x100, node_id);
    let graph = BehaviorGraph::from_runtime_bytes(&bytes).expect("graph with source");

    let entity = app.world.spawn();
    let entity_id = app.world.assign_id(entity);
    let mut brains = BehaviorRuntimeSet::default();
    let instance = brains.insert(BehaviorInstance::new(
        BehaviorOwner::new(entity, 1, 0),
        crate::BehaviorVm::new(graph),
    ));
    app.world.add_component(entity, brains);

    let records = provider.capture(&app.world, &[]).expect("capture succeeds");
    let brain = records
        .iter()
        .find_map(
            |record| match typed_payload::decode(BEHAVIOR_RECORD_PAYLOAD, &record.payload) {
                Ok(BehaviorRecord::Brain { conditions, .. }) => Some((record.identity, conditions)),
                _ => None,
            },
        )
        .expect("brain record decodes with typed payload");
    assert_eq!(brain.0.entity, entity_id);
    assert_eq!(
        brain.0.graph_revision.map(|rev| (rev.graph.as_u128(), rev.revision)),
        Some((graph_id, revision))
    );
    assert_eq!(brain.1.len(), 1);
    assert_eq!(brain.1[0].name, "Ready");
    assert_eq!(brain.1[0].forced, None);
    let leaf = brain.1[0].leaf;

    let stale = typed_payload::encode(
        BEHAVIOR_COMMAND_PAYLOAD,
        &BehaviorCommand::ForceCondition {
            entity: entity_id.to_string(),
            instance: instance.to_bits(),
            revision: Some(revision + 1),
            leaf,
            value: Some(true),
        },
    )
    .expect("command encodes");
    let refused = provider
        .command(&mut app.world, &stale)
        .expect_err("stale revision must fail");
    assert!(refused.to_string().contains("revision"), "{refused}");

    let force = typed_payload::encode(
        BEHAVIOR_COMMAND_PAYLOAD,
        &BehaviorCommand::ForceCondition {
            entity: entity_id.to_string(),
            instance: instance.to_bits(),
            revision: Some(revision),
            leaf,
            value: Some(true),
        },
    )
    .expect("command encodes");
    let updated = provider
        .command(&mut app.world, &force)
        .expect("command for running revision succeeds");
    let forced = updated
        .iter()
        .find_map(
            |record| match typed_payload::decode(BEHAVIOR_RECORD_PAYLOAD, &record.payload) {
                Ok(BehaviorRecord::Brain { conditions, .. }) => Some(conditions[0].forced),
                _ => None,
            },
        )
        .expect("updated brain record decodes");
    assert_eq!(forced, Some(true));
}
