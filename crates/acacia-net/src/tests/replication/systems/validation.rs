use std::sync::Arc;

use acacia_ecs::World;
#[cfg(feature = "script-replication")]
use acacia_script_fields::field_map::FieldMapResource;
#[cfg(feature = "script-replication")]
use {
    acacia_script_fields::{GCHandle, ScriptReferenceTable},
    acacia_scripting_core::{
        CallbackMask, ManagedScriptEntry, ManagedScriptStore, ScriptSlot, ScriptTypeId,
    },
};

use super::*;
use crate::core::net::ConnectionId;
#[cfg(feature = "script-replication")]
use crate::replication::entity::InboundEntityLeaseState;
use crate::replication::entity::{InboundEntityDomain, NetworkEntityMappings};
use crate::replication::registry::{ReplicatedTypeRecord, ReplicationRegistry};
#[cfg(feature = "script-replication")]
use crate::replication::systems::client_apply::apply_message;
use crate::replication::systems::client_apply::prepare_message;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ComponentReplica(u32);

acacia_ecs::impl_component!(ComponentReplica);

fn replication_record(
    wire_id: ReplicatedTypeId,
    rust_type_id: ComponentTypeId,
    validate_full: impl Fn(&[u8]) -> Result<(), String> + Send + Sync + 'static,
) -> ReplicatedTypeRecord {
    ReplicatedTypeRecord {
        wire_id,
        rust_type_id,
        type_name: "ValidationReplica",
        encode_full: Arc::new(|_, _, _| false),
        encode_delta: Arc::new(|_, _, _| None),
        prepare_full: Arc::new(move |bytes| {
            validate_full(bytes)?;
            let apply: crate::replication::registry::PreparedComponentApply = Box::new(|_, _| {});
            Ok(apply)
        }),
        prepare_delta: Arc::new(|_, _, _| {
            let apply: crate::replication::registry::PreparedComponentApply = Box::new(|_, _| {});
            Ok(apply)
        }),
    }
}

fn component_replication_registry() -> ReplicationRegistry {
    let mut registry = ReplicationRegistry::new();
    registry.insert(ReplicatedTypeRecord {
        wire_id: ReplicatedTypeId(91),
        rust_type_id: ComponentTypeId::of::<ComponentReplica>(),
        type_name: "ComponentReplica",
        encode_full: Arc::new(|_, _, _| false),
        encode_delta: Arc::new(|_, _, _| None),
        prepare_full: Arc::new(|_| {
            let apply: crate::replication::registry::PreparedComponentApply =
                Box::new(|world, entity| {
                    world.add_component(entity, ComponentReplica(77));
                });
            Ok(apply)
        }),
        prepare_delta: Arc::new(|_, _, _| {
            let apply: crate::replication::registry::PreparedComponentApply =
                Box::new(|world, entity| {
                    world.add_component(entity, ComponentReplica(77));
                });
            Ok(apply)
        }),
    });
    registry
}

fn empty_world(registry: ReplicationRegistry) -> World {
    let mut world = World::new();
    world.insert_resource(NetworkEntityMappings::new());
    world.insert_resource(registry);
    world
}

#[test]
fn validation_rejects_duplicate_spawn_identity() {
    let world = empty_world(ReplicationRegistry::new());
    let peer = ConnectionId(1);
    let id = network_id(1);
    let message = ReplicationMessage {
        tick: 1,
        spawns: vec![id, id],
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: Vec::new(),
    };

    let error = prepare_message(&world, peer, &message)
        .err()
        .expect("duplicate identity must be rejected");
    assert!(error.contains("duplicate spawn identity"));
}

#[test]
fn validation_rejects_unknown_network_and_component_identities() {
    let known_type = ReplicatedTypeId(10);
    let mut registry = ReplicationRegistry::new();
    registry.insert(replication_record(known_type, ComponentTypeId(10), |_| {
        Ok(())
    }));
    let mut world = empty_world(registry);
    let peer = ConnectionId(2);
    let mapped_id = network_id(1);
    let unknown_id = network_id(2);
    let entity = world.spawn();
    world
        .resource_mut::<NetworkEntityMappings>()
        .insert(peer, mapped_id, entity, InboundEntityDomain::Components)
        .unwrap();

    let unknown_entity = ReplicationMessage {
        tick: 1,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![DeltaEntry {
            entity: unknown_id,
            type_id: known_type.raw(),
            full: true,
            payload: Vec::new(),
        }],
    };
    assert!(
        prepare_message(&world, peer, &unknown_entity)
            .err()
            .expect("unknown network identity must be rejected")
            .contains("is not mapped")
    );

    let unknown_type = ReplicationMessage {
        tick: 1,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![DeltaEntry {
            entity: mapped_id,
            type_id: 11,
            full: true,
            payload: Vec::new(),
        }],
    };
    assert!(
        prepare_message(&world, peer, &unknown_type)
            .err()
            .expect("unknown component identity must be rejected")
            .contains("is not registered")
    );

    let reserved_id = network_id(3);
    let reserved_entity = world.spawn();
    world
        .resource_mut::<NetworkEntityMappings>()
        .reserve(
            peer,
            reserved_id,
            reserved_entity,
            InboundEntityDomain::Components,
        )
        .unwrap();
    let missing_spawn = ReplicationMessage {
        tick: 1,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![DeltaEntry {
            entity: reserved_id,
            type_id: known_type.raw(),
            full: true,
            payload: Vec::new(),
        }],
    };
    assert!(
        prepare_message(&world, peer, &missing_spawn)
            .err()
            .expect("reserved identity must require a spawn")
            .contains("without a spawn")
    );
}

#[test]
fn validation_dry_runs_every_payload_before_structural_apply() {
    let first_type = ReplicatedTypeId(20);
    let second_type = ReplicatedTypeId(21);
    let mut registry = ReplicationRegistry::new();
    registry.insert(replication_record(first_type, ComponentTypeId(20), |_| {
        Ok(())
    }));
    registry.insert(replication_record(second_type, ComponentTypeId(21), |_| {
        Err("invalid payload".to_owned())
    }));
    let world = empty_world(registry);
    let peer = ConnectionId(3);
    let id = network_id(1);
    let message = ReplicationMessage {
        tick: 1,
        spawns: vec![id],
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![
            DeltaEntry {
                entity: id,
                type_id: first_type.raw(),
                full: true,
                payload: vec![1],
            },
            DeltaEntry {
                entity: id,
                type_id: second_type.raw(),
                full: true,
                payload: vec![2],
            },
        ],
    };

    assert!(prepare_message(&world, peer, &message).is_err());
    assert!(
        world
            .resource::<NetworkEntityMappings>()
            .resolve(peer, id)
            .is_none()
    );
    assert_eq!(world.resource::<NetworkEntityMappings>().len(), 0);
}

#[test]
fn validation_rejects_component_removal_conflicts() {
    let mut world = empty_world(component_replication_registry());
    world.register_clonable_component::<ComponentReplica>("ComponentReplica");
    let peer = ConnectionId(4);
    let id = network_id(1);
    let entity = world.spawn();
    world.add_component(entity, ComponentReplica(5));
    world
        .resource_mut::<NetworkEntityMappings>()
        .insert(peer, id, entity, InboundEntityDomain::Components)
        .unwrap();
    let message = ReplicationMessage {
        tick: 1,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: vec![ComponentRemoval {
            entity: id,
            type_id: 91,
        }],
        entries: vec![DeltaEntry {
            entity: id,
            type_id: 91,
            full: true,
            payload: Vec::new(),
        }],
    };

    let error = prepare_message(&world, peer, &message)
        .err()
        .expect("removal and update for one component must conflict");
    assert!(error.contains("duplicate or conflicting component identity"));
    assert_eq!(
        *world.get_component::<ComponentReplica>(entity).unwrap(),
        ComponentReplica(5)
    );
}

#[test]
#[cfg(feature = "script-replication")]
fn component_domain_release_preserves_ecs_ir_state_until_final_lease() {
    let mut world = empty_world(component_replication_registry());
    world.register_clonable_component::<ComponentReplica>("ComponentReplica");
    ScriptReferenceTable::register(&mut world);
    let field_map = FieldMapResource::from_entries(Vec::new());
    let reference_schema = field_map.reference_schema();
    world.insert_resource(field_map);

    let peer = ConnectionId(31);
    let network_id = network_id(301);
    let entity = world.spawn();
    let script_type_id = ScriptTypeId(17);
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let mut scripts = ManagedScriptStore::new();
    scripts
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(1), entity_bits, CallbackMask::NONE),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(scripts);
    let mut references = ScriptReferenceTable::new(reference_schema);
    references.bind_entity(entity).unwrap();
    world.add_component(entity, references);
    world
        .resource_mut::<NetworkEntityMappings>()
        .insert(peer, network_id, entity, InboundEntityDomain::EcsIr)
        .unwrap();

    let spawn = ReplicationMessage {
        tick: 1,
        spawns: vec![network_id],
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![DeltaEntry {
            entity: network_id,
            type_id: 91,
            full: true,
            payload: Vec::new(),
        }],
    };
    let prepared = prepare_message(&world, peer, &spawn).unwrap();
    apply_message(&mut world, peer, &spawn, prepared).unwrap();
    assert_eq!(
        world
            .resource::<NetworkEntityMappings>()
            .resolve_inbound(peer, network_id),
        Ok(Some(entity))
    );
    assert_eq!(
        *world.get_component::<ComponentReplica>(entity).unwrap(),
        ComponentReplica(77)
    );

    let removal = ReplicationMessage {
        tick: 2,
        spawns: Vec::new(),
        despawns: Vec::new(),
        removals: vec![ComponentRemoval {
            entity: network_id,
            type_id: 91,
        }],
        entries: Vec::new(),
    };
    let prepared = prepare_message(&world, peer, &removal).unwrap();
    apply_message(&mut world, peer, &removal, prepared).unwrap();
    assert!(world.is_alive(entity));
    assert!(world.get_component::<ComponentReplica>(entity).is_none());
    assert!(
        world
            .resource::<ManagedScriptStore>()
            .contains(entity, script_type_id)
    );
    assert!(
        world
            .get_component::<ScriptReferenceTable>(entity)
            .is_some()
    );
    assert_eq!(
        world.resource::<NetworkEntityMappings>().inbound_state(
            peer,
            network_id,
            InboundEntityDomain::Components
        ),
        Ok(Some(InboundEntityLeaseState::Active))
    );

    let despawn = ReplicationMessage {
        tick: 3,
        spawns: Vec::new(),
        despawns: vec![network_id],
        removals: Vec::new(),
        entries: Vec::new(),
    };
    let prepared = prepare_message(&world, peer, &despawn).unwrap();
    apply_message(&mut world, peer, &despawn, prepared).unwrap();
    assert!(world.is_alive(entity));
    assert!(world.get_component::<ComponentReplica>(entity).is_none());
    assert!(
        world
            .resource::<ManagedScriptStore>()
            .contains(entity, script_type_id)
    );
    assert!(
        world
            .get_component::<ScriptReferenceTable>(entity)
            .is_some()
    );
    let mappings = world.resource::<NetworkEntityMappings>();
    assert_eq!(
        mappings.inbound_state(peer, network_id, InboundEntityDomain::Components),
        Ok(None)
    );
    assert_eq!(
        mappings.inbound_state(peer, network_id, InboundEntityDomain::EcsIr),
        Ok(Some(InboundEntityLeaseState::Active))
    );
    drop(mappings);

    let final_release = world
        .resource_mut::<NetworkEntityMappings>()
        .release_inbound(peer, network_id, InboundEntityDomain::EcsIr)
        .unwrap();
    assert!(final_release.physical_removed);
    assert!(world.despawn(entity));
    assert!(!world.is_alive(entity));
}
