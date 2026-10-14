use std::cell::RefCell;
use std::sync::Arc;

use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use acacia_net::core::net::ConnectionId;
use acacia_net::replication::bridge::{
    ReplicationBridgeRole, ReplicationBridgeSession, MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER,
};
use acacia_net::replication::ecs_ir_client::EcsIrClientReplication;
use acacia_net::replication::ecs_ir_server::EcsIrServerReplication;
use acacia_net::replication::ecs_ir_wire::{
    decode_ecs_ir_message, EcsIrMessage, EcsIrSnapshotBatch,
};
use acacia_net::replication::entity::{
    NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry,
};
use acacia_net::replication::script::{
    decode_script_snapshot, discover_world_script_replication_catalog, encode_script_snapshot,
    NativeScriptReplication, ScriptFieldRecord, ScriptFieldStorage, ScriptReplicationCatalog,
    ScriptSnapshot,
};
use acacia_script_rs::{
    attach_pending_native_scripts, install_native_script_teardown_observer, read_component,
    register_script_components, script, Awake, NativeScriptRegistry, OnDestroy, ScriptCtx,
};
use acacia_scripting_core::field_map::{
    seal_script_layout_fingerprint, FieldBlobEntry, FieldEntry, FieldMapResource,
    ReplicationPolicy, DYNAMIC_TAG_I32,
};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::{
    CallbackMask, GCHandle, ManagedScriptEntry, ManagedScriptStore, PendingScriptFields,
    ScriptDispatchScope, ScriptMutationBatch, ScriptReferenceTable, ScriptSlot, ScriptTypeId,
    ScriptTypeMap,
};

const PEER: ConnectionId = ConnectionId(7);
const MANAGED: ScriptTypeId = ScriptTypeId(0xa100_0000_0000_0001);

#[path = "native_replication/assets.rs"]
mod assets;
#[path = "native_replication/clock.rs"]
mod clock;
#[path = "native_replication/commands.rs"]
mod commands;
#[path = "native_replication/contracts.rs"]
mod contracts;
#[cfg(feature = "interest")]
#[path = "native_replication/interest.rs"]
mod interest;
#[cfg(feature = "dimension-2d")]
#[path = "native_replication/nodes.rs"]
mod nodes;
#[path = "native_replication/ownership.rs"]
mod ownership;
#[path = "native_replication/readiness.rs"]
mod readiness;

fn with_destroyed<R>(f: impl FnOnce(&RefCell<Vec<i32>>) -> R) -> R {
    thread_local! {
        static DESTROYED: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    }
    DESTROYED.with(f)
}

#[script]
#[derive(Clone, Default)]
struct Player {
    #[replicated(predict)]
    health: i32,
    #[replicated]
    name: String,
    #[replicated]
    inventory: Vec<i32>,
    #[field]
    local_label: String,
    awake_health: i32,
    local_counter: u32,
}

impl Awake for Player {
    fn awake(&mut self, _cx: &mut ScriptCtx) {
        self.awake_health = self.health;
    }
}

impl OnDestroy for Player {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        with_destroyed(|values| values.borrow_mut().push(self.health));
    }
}

struct Fixture {
    world: World,
    registry: Arc<NativeScriptRegistry>,
    component: ComponentTypeId,
    catalog: ScriptReplicationCatalog,
}

impl Fixture {
    fn new(mixed: bool) -> Self {
        let mut world = World::new();
        world.register_component::<acacia_net::authority::NetworkOwner>("NetworkOwner");
        PendingScriptFields::register(&mut world);
        ScriptReferenceTable::register(&mut world);
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(NetworkEntityRegistry::new());
        world.insert_resource(NetworkEntityMappings::new());
        if mixed {
            let metadata = FieldBlobEntry {
                type_id: MANAGED.0,
                layout_fingerprint: 0,
                network_schema_id: 0,
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    type_tag: DYNAMIC_TAG_I32,
                    replication: ReplicationPolicy::replicated(false, false),
                    ecs_offset: 0,
                    name: "Health".into(),
                }],
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 4],
                dynamic_defaults: Vec::new(),
            };
            let metadata = seal_script_layout_fingerprint(metadata).unwrap();
            let mut types = ScriptTypeMap::new();
            types.register(
                MANAGED,
                "Game.Health".into(),
                metadata.layout_fingerprint,
                CallbackMask::NONE,
            );
            types.register_field_blob(MANAGED, 4, 4, 4);
            world.insert_resource(types);
            world.insert_resource(FieldMapResource::from_entries(vec![metadata]));
        }
        let mut registry = NativeScriptRegistry::new();
        registry.register_linked(None).unwrap();
        register_script_components(&mut world, &mut registry).unwrap();
        let registry = Arc::new(registry);
        let component = registry.iter().next().unwrap().component_type_id().unwrap();
        install_native_script_teardown_observer(&mut world, registry.clone());
        world.insert_resource(NativeScriptReplication::new(registry.clone()).unwrap());
        let catalog = discover_world_script_replication_catalog(&world).unwrap();
        Self {
            world,
            registry,
            component,
            catalog,
        }
    }

    fn spawn(&mut self, health: i32, mixed: bool) -> Entity {
        let entity = self.world.spawn();
        self.write(
            entity,
            Player {
                health,
                name: "Acacia".into(),
                inventory: vec![2, 3],
                local_label: "server only".into(),
                local_counter: 42,
                ..Player::default()
            },
        );
        if mixed {
            self.world
                .resource_mut::<ManagedScriptStore>()
                .insert(
                    entity,
                    MANAGED,
                    ManagedScriptEntry::new(
                        ScriptSlot::new(GCHandle(0), entity_bits(entity), CallbackMask::NONE),
                        150i32.to_le_bytes().to_vec(),
                    ),
                    4,
                )
                .unwrap();
        }
        entity
    }

    fn read(&self, entity: Entity) -> Player {
        read_component::<Player>(
            WorldAccess::from_shared(&self.world),
            entity,
            self.component,
        )
        .unwrap()
        .clone()
    }

    fn write(&mut self, entity: Entity, value: Player) {
        self.world
            .add_boxed_component_by_id(entity, self.component, Box::new(value))
            .unwrap();
    }

    fn replica(&self, network_id: NetworkEntityId) -> Entity {
        self.world
            .resource::<NetworkEntityMappings>()
            .resolve_inbound(PEER, network_id)
            .unwrap()
            .unwrap()
    }

    fn activate(&mut self) {
        let report = attach_pending_native_scripts(&mut self.world, &self.registry);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
    }
}

fn entity_bits(entity: Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

fn bridge() -> ReplicationBridgeSession {
    let bridge = ReplicationBridgeSession::new();
    bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
    bridge.connect_peer(PEER).unwrap();
    bridge
}

fn take_bytes(bridge: &ReplicationBridgeSession) -> Vec<u8> {
    let mut bytes = vec![0; bridge.next_outbound_len().unwrap().unwrap()];
    let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
    bridge.complete_outbound(lease.id, true).unwrap();
    bytes
}

fn take_batch(bridge: &ReplicationBridgeSession) -> EcsIrSnapshotBatch {
    match decode_ecs_ir_message(&take_bytes(bridge)).unwrap() {
        EcsIrMessage::Snapshot(batch) => batch,
        other => panic!("unexpected message {other:?}"),
    }
}

fn emit(
    server: &mut EcsIrServerReplication,
    fixture: &mut Fixture,
    bridge: &ReplicationBridgeSession,
) {
    let report = server
        .emit(
            &mut fixture.world,
            &fixture.catalog,
            &[PEER],
            bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert!(report.terminal_failures().is_empty(), "{report:?}");
    assert!(report.journal_covered(), "{report:?}");
}

#[test]
fn typed_scripts_replicate_in_native_and_mixed_worlds() {
    for mixed in [false, true] {
        let mut source = Fixture::new(mixed);
        let mut target = Fixture::new(mixed);
        assert_eq!(source.catalog.schema(), target.catalog.schema());
        let entity = source.spawn(120, mixed);
        let bridge = bridge();
        let mut server = EcsIrServerReplication::new();
        let mut client = EcsIrClientReplication::default();
        emit(&mut server, &mut source, &bridge);
        let network_id = source
            .world
            .resource::<NetworkEntityRegistry>()
            .id_for(entity)
            .unwrap();
        let first = take_batch(&bridge);
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &first)
            .unwrap();
        let replica = target.replica(network_id);
        target.activate();
        let initial = target.read(replica);
        assert_eq!((initial.health, initial.awake_health), (120, 120));
        assert_eq!(initial.name, "Acacia");
        assert_eq!(initial.inventory, [2, 3]);
        assert!(initial.local_label.is_empty());
        assert_eq!(initial.local_counter, 0);
        let native_type = target.registry.iter().next().unwrap().type_id();
        assert!(!target
            .world
            .resource::<ManagedScriptStore>()
            .contains(replica, native_type));
        if mixed {
            assert_eq!(
                target
                    .world
                    .resource::<ManagedScriptStore>()
                    .get(replica, MANAGED)
                    .unwrap()
                    .fixed_fields(),
                &150i32.to_le_bytes()
            );
        }
        target.write(
            replica,
            Player {
                local_label: "client only".into(),
                local_counter: 9,
                ..initial
            },
        );
        source.write(
            entity,
            Player {
                health: 80,
                name: "Renamed".into(),
                inventory: vec![5],
                ..source.read(entity)
            },
        );
        emit(&mut server, &mut source, &bridge);
        let update = take_batch(&bridge);
        client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &update)
            .unwrap();
        let updated = target.read(replica);
        assert_eq!(
            (updated.health, updated.awake_health, updated.local_counter),
            (80, 120, 9)
        );
        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.inventory, [5]);
        assert_eq!(updated.local_label, "client only");
        emit(&mut server, &mut source, &bridge);
        assert!(bridge.next_outbound_len().unwrap().is_none());
        assert!(client
            .apply_snapshot(&mut target.world, PEER, &target.catalog, &update)
            .is_err());

        let mut late = Fixture::new(mixed);
        let late_bridge = self::bridge();
        let mut late_server = EcsIrServerReplication::new();
        emit(&mut late_server, &mut source, &late_bridge);
        let mut late_client = EcsIrClientReplication::default();
        late_client
            .apply_snapshot(
                &mut late.world,
                PEER,
                &late.catalog,
                &take_batch(&late_bridge),
            )
            .unwrap();
        assert_eq!(late.read(late.replica(network_id)).health, 80);

        with_destroyed(|values| values.borrow_mut().clear());
        source
            .world
            .resource_mut::<ManagedScriptStore>()
            .remove_entity(entity);
        assert!(source.world.despawn(entity));
        emit(&mut server, &mut source, &bridge);
        client
            .apply_snapshot(
                &mut target.world,
                PEER,
                &target.catalog,
                &take_batch(&bridge),
            )
            .unwrap();
        assert!(!target.world.is_alive(replica), "mixed={mixed}");
        with_destroyed(|values| assert_eq!(*values.borrow(), [80, 80]));
        assert_eq!(late_client.clear_peer(&mut late.world, PEER).unwrap(), 1);
        assert!(late
            .world
            .entities(acacia_ecs::IncludeInactive)
            .next()
            .is_none());
    }
}

#[test]
fn native_changes_survive_bridge_backpressure() {
    let mut source = Fixture::new(false);
    let entity = source.spawn(120, false);
    let bridge = bridge();
    let mut server = EcsIrServerReplication::new();
    emit(&mut server, &mut source, &bridge);
    take_batch(&bridge);
    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        bridge.enqueue_outbound(PEER, vec![0]).unwrap();
    }
    source.write(
        entity,
        Player {
            health: 65,
            ..source.read(entity)
        },
    );
    let report = server
        .emit(
            &mut source.world,
            &source.catalog,
            &[PEER],
            &bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert!(!report.journal_covered());
    assert_eq!(report.blocked_peers(), [PEER]);
    while bridge.next_outbound_len().unwrap().is_some() {
        take_bytes(&bridge);
    }
    emit(&mut server, &mut source, &bridge);
    assert_eq!(take_batch(&bridge).scripts().len(), 1);
    emit(&mut server, &mut source, &bridge);
    assert!(bridge.next_outbound_len().unwrap().is_none());
}

#[test]
fn removing_and_reattaching_a_native_script_preserves_its_managed_sibling() {
    let mut source = Fixture::new(true);
    let mut target = Fixture::new(true);
    let entity = source.spawn(120, true);
    let bridge = bridge();
    let mut server = EcsIrServerReplication::new();
    let mut client = EcsIrClientReplication::default();
    emit(&mut server, &mut source, &bridge);
    client
        .apply_snapshot(
            &mut target.world,
            PEER,
            &target.catalog,
            &take_batch(&bridge),
        )
        .unwrap();
    target.activate();
    let network_id = source
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    let replica = target.replica(network_id);
    let type_id = source.registry.iter().next().unwrap().type_id();
    with_destroyed(|values| values.borrow_mut().clear());
    acacia_script_rs::detach_native_script(&mut source.world, &source.registry, entity, type_id)
        .unwrap();
    emit(&mut server, &mut source, &bridge);
    client
        .apply_snapshot(
            &mut target.world,
            PEER,
            &target.catalog,
            &take_batch(&bridge),
        )
        .unwrap();
    assert!(target.world.is_alive(replica));
    assert!(target
        .world
        .component_added_at(replica, target.component)
        .is_none());
    assert!(target
        .world
        .resource::<ManagedScriptStore>()
        .contains(replica, MANAGED));
    with_destroyed(|values| assert_eq!(*values.borrow(), [120, 120]));
    source.write(
        entity,
        Player {
            health: 35,
            ..Player::default()
        },
    );
    emit(&mut server, &mut source, &bridge);
    client
        .apply_snapshot(
            &mut target.world,
            PEER,
            &target.catalog,
            &take_batch(&bridge),
        )
        .unwrap();
    target.activate();
    let reattached = target.read(replica);
    assert_eq!((reattached.health, reattached.awake_health), (35, 35));
}

fn mutate_before_commit(world: &mut World, operation: &mut dyn FnMut(&mut World)) -> bool {
    let (component, entity, mut value) = {
        let native = world.resource::<TestNativeColumn>();
        let entity = world.entities(acacia_ecs::IncludeInactive).next().unwrap();
        let value = read_component::<Player>(WorldAccess::from_shared(world), entity, native.0)
            .unwrap()
            .clone();
        (native.0, entity, value)
    };
    value.health = 911;
    world
        .add_boxed_component_by_id(entity, component, Box::new(value))
        .unwrap();
    operation(world);
    true
}

struct TestNativeColumn(ComponentTypeId);
impl acacia_ecs::Resource for TestNativeColumn {}

#[test]
fn native_mutation_between_prepare_and_commit_rejects_the_whole_batch() {
    let mut source = Fixture::new(true);
    let mut target = Fixture::new(true);
    let entity = source.spawn(120, true);
    let bridge = bridge();
    let mut server = EcsIrServerReplication::new();
    let mut client = EcsIrClientReplication::default();
    emit(&mut server, &mut source, &bridge);
    client
        .apply_snapshot(
            &mut target.world,
            PEER,
            &target.catalog,
            &take_batch(&bridge),
        )
        .unwrap();
    source.write(
        entity,
        Player {
            health: 80,
            ..source.read(entity)
        },
    );
    emit(&mut server, &mut source, &bridge);
    let update = take_batch(&bridge);
    target
        .world
        .insert_resource(TestNativeColumn(target.component));
    target
        .world
        .insert_resource(ScriptDispatchScope::new(mutate_before_commit));
    assert!(client
        .apply_snapshot(&mut target.world, PEER, &target.catalog, &update)
        .is_err());
    assert_eq!(client.last_applied(PEER).unwrap().get(), 1);
    let replica = target
        .world
        .entities(acacia_ecs::IncludeInactive)
        .next()
        .unwrap();
    assert_eq!(target.read(replica).health, 911);
    target.world.remove_resource::<ScriptDispatchScope>();
    client
        .apply_snapshot(&mut target.world, PEER, &target.catalog, &update)
        .unwrap();
    assert_eq!(target.read(replica).health, 80);
}

#[test]
fn malformed_native_field_rejects_mixed_spawn_without_publishing_storage() {
    let mut source = Fixture::new(true);
    let mut target = Fixture::new(true);
    source.spawn(120, true);
    let bridge = bridge();
    let mut server = EcsIrServerReplication::new();
    let mut client = EcsIrClientReplication::default();
    emit(&mut server, &mut source, &bridge);
    let batch = take_batch(&bridge);
    let native_id = source.registry.iter().next().unwrap().type_id().0;
    let scripts = batch
        .scripts()
        .iter()
        .map(|bytes| {
            let snapshot = decode_script_snapshot(bytes).unwrap();
            if snapshot.script_type_id() != native_id {
                return bytes.clone();
            }
            let fields = snapshot
                .fields()
                .iter()
                .map(|field| {
                    if field.storage() == ScriptFieldStorage::Dynamic {
                        ScriptFieldRecord::try_new(
                            field.field_id().get(),
                            field.storage(),
                            field.policy(),
                            vec![255],
                        )
                        .unwrap()
                    } else {
                        field.clone()
                    }
                })
                .collect();
            encode_script_snapshot(
                &ScriptSnapshot::try_new(
                    snapshot.entity(),
                    native_id,
                    snapshot.layout_id(),
                    snapshot.network_schema_id(),
                    fields,
                    None,
                )
                .unwrap(),
            )
            .unwrap()
        })
        .collect();
    let corrupt = EcsIrSnapshotBatch::new(
        batch.sequence(),
        batch.time(),
        batch.spawns().to_vec(),
        Vec::new(),
        Vec::new(),
        scripts,
    )
    .unwrap();
    let cursor = target.world.change_cursor();
    assert!(client
        .apply_snapshot(&mut target.world, PEER, &target.catalog, &corrupt)
        .is_err());
    assert_eq!(target.world.change_cursor(), cursor);
    assert!(target
        .world
        .entities(acacia_ecs::IncludeInactive)
        .next()
        .is_none());
    assert!(target
        .world
        .resource::<ManagedScriptStore>()
        .iter()
        .next()
        .is_none());
    assert!(client.last_applied(PEER).is_none());
    client
        .apply_snapshot(&mut target.world, PEER, &target.catalog, &batch)
        .unwrap();
    let entity = target
        .world
        .entities(acacia_ecs::IncludeInactive)
        .next()
        .unwrap();
    assert_eq!(target.read(entity).health, 120);
}
