//! The replicated script that the script-replication tests share, and the worlds that hold it.

use std::cell::RefCell;
use std::sync::Arc;

use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use acacia_net::core::net::ConnectionId;
use acacia_net::network_methods;
use acacia_net::replication::entity::{NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry};
use acacia_net::replication::script::{
    NativeScriptReplication, ScriptReplicationCatalog, discover_world_script_replication_catalog,
};
use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, FieldBlobEntry, FieldEntry, FieldMapResource, ReplicationPolicy,
    reflection::seal_script_layout_fingerprint,
};
use acacia_script_fields::{GCHandle, PendingScriptFields, ScriptReferenceTable};
use acacia_script_host::{
    access::read_component, attach::attach_pending_native_scripts, registry::NativeScriptRegistry,
    storage::register_script_components, teardown::install_native_script_teardown_observer,
};
use acacia_script_rs::script::{Awake, LateUpdate, OnDestroy, ScriptCtx, script};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::{
    CallbackMask, ManagedScriptEntry, ManagedScriptStore, ScriptSlot, ScriptTypeId, ScriptTypeMap,
};

// Every test that connects a session also needs interest.
#[cfg(feature = "interest")]
pub(crate) mod session;

pub(crate) const PEER: ConnectionId = ConnectionId(7);
pub(crate) const MANAGED: ScriptTypeId = ScriptTypeId::from_raw_unchecked(0xa100_0000_0000_0001);

pub(crate) fn with_destroyed<R>(f: impl FnOnce(&RefCell<Vec<i32>>) -> R) -> R {
    thread_local! {
        static DESTROYED: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    }
    DESTROYED.with(f)
}

#[script]
#[derive(Clone, Default)]
pub(crate) struct Player {
    #[replicated(predict)]
    pub(crate) health: i32,
    #[replicated]
    pub(crate) name: String,
    #[replicated]
    pub(crate) inventory: Vec<i32>,
    #[field]
    pub(crate) local_label: String,
    pub(crate) awake_health: i32,
    pub(crate) local_counter: u32,
    /// The health each of its late updates sets, if any.
    pub(crate) late_health: Option<i32>,
    /// The calls its RPC handlers received, in order.
    pub(crate) received: Vec<u32>,
}

#[network_methods]
impl Player {
    #[client_rpc(target = "all")]
    fn tell_all(&mut self, _ctx: &mut ScriptCtx<'_>, call: u32) {
        self.received.push(call);
    }

    #[client_rpc(target = "owner")]
    fn tell_owner(&mut self, _ctx: &mut ScriptCtx<'_>, call: u32) {
        self.received.push(call);
    }

    #[client_rpc(target = "others")]
    fn tell_others(&mut self, _ctx: &mut ScriptCtx<'_>, call: u32) {
        self.received.push(call);
    }

    #[client_rpc(target = "single")]
    fn tell_single(&mut self, _ctx: &mut ScriptCtx<'_>, call: u32) {
        self.received.push(call);
    }

    #[server_rpc]
    fn ask_server(&mut self, _ctx: &mut ScriptCtx<'_>, call: u32) {
        self.received.push(call);
    }
}

impl Awake for Player {
    fn awake(&mut self, _cx: &mut ScriptCtx) {
        self.awake_health = self.health;
    }
}

impl LateUpdate for Player {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        if let Some(health) = self.late_health {
            self.health = health;
        }
    }
}

impl OnDestroy for Player {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        with_destroyed(|values| values.borrow_mut().push(self.health));
    }
}

/// A script with every replicated field set, and server-only fields a replica must not receive.
fn player(health: i32) -> Player {
    Player {
        health,
        name: "Acacia".into(),
        inventory: vec![2, 3],
        local_label: "server only".into(),
        local_counter: 42,
        ..Player::default()
    }
}

fn read_player(world: &World, component: ComponentTypeId, entity: Entity) -> Player {
    read_component::<Player>(WorldAccess::from_shared(world), entity, component)
        .unwrap()
        .clone()
}

fn write_player(world: &mut World, component: ComponentTypeId, entity: Entity, value: Player) {
    world
        .add_boxed_component_by_id(entity, component, Box::new(value))
        .unwrap();
}

fn attach_scripts(world: &mut World, registry: &NativeScriptRegistry) {
    let report = attach_pending_native_scripts(world, registry);
    assert!(report.failures.is_empty(), "{:?}", report.failures);
}

/// A world that holds the replicated script, its registry and its catalog.
pub(crate) struct Fixture {
    pub(crate) world: World,
    pub(crate) registry: Arc<NativeScriptRegistry>,
    pub(crate) component: ComponentTypeId,
    pub(crate) catalog: ScriptReplicationCatalog,
}

impl Fixture {
    pub(crate) fn new(mixed: bool) -> Self {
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
                type_id: MANAGED.value(),
                layout_fingerprint: 0,
                network_schema_id: 0,
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    former_names: Vec::new(),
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

    pub(crate) fn spawn(&mut self, health: i32, mixed: bool) -> Entity {
        let entity = self.world.spawn();
        self.write(entity, player(health));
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

    pub(crate) fn read(&self, entity: Entity) -> Player {
        read_player(&self.world, self.component, entity)
    }

    pub(crate) fn write(&mut self, entity: Entity, value: Player) {
        write_player(&mut self.world, self.component, entity, value);
    }

    pub(crate) fn replica(&self, network_id: NetworkEntityId) -> Entity {
        self.world
            .resource::<NetworkEntityMappings>()
            .resolve_inbound(PEER, network_id)
            .unwrap()
            .unwrap()
    }

    pub(crate) fn activate(&mut self) {
        attach_scripts(&mut self.world, &self.registry);
    }
}

fn entity_bits(entity: Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}
