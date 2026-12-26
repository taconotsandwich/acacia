use super::*;
use crate::authority::NetworkOwner;
#[cfg(feature = "native-script-replication")]
use crate::replication::script::NativeScriptReplication;
use crate::replication::script::discover_world_script_replication_catalog;
use crate::replication::{NetworkEntityOwner, ReplicationWireError};
use acacia_core::AssetId;
#[cfg(feature = "native-script-replication")]
use acacia_core::ComponentTypeId;
use acacia_ecs::hierarchy::Parent;
use acacia_node::{NodeDimension, NodeInstanceSource, NodeRole};

use crate::test_node_assets::role;

#[cfg(not(target_arch = "wasm32"))]
mod proptest_tests;
mod roles;

const HEALTH: ScriptTypeId = ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID);
/// A script type that requires [`HEALTH`].
const ARMOR: ScriptTypeId = ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID + 1);

const FIRST: ConnectionId = ConnectionId(7);
const SECOND: ConnectionId = ConnectionId(8);
const BOTH: [ConnectionId; 2] = [FIRST, SECOND];

#[cfg(feature = "native-script-replication")]
#[acacia_script_rs::script::script]
#[derive(Clone, Default)]
struct Beacon {
    #[replicated]
    value: u32,
}

#[derive(Clone, Copy, Debug)]
enum Script {
    Managed(ScriptTypeId),
    #[cfg(feature = "native-script-replication")]
    Beacon,
}

const SCRIPTS: &[Script] = &[
    Script::Managed(HEALTH),
    Script::Managed(ARMOR),
    #[cfg(feature = "native-script-replication")]
    Script::Beacon,
];

type Sent = Vec<(ConnectionId, SnapshotBatch)>;

/// A script as a client has it: the [`RuntimeScriptStorage::insertion`] that it
/// was made for, and the value of its field.
type Held = (u64, Vec<u8>);

/// A server with the clients [`BOTH`], and a world of nodes.
struct Scene {
    world: World,
    catalog: ScriptReplicationCatalog,
    server: ServerReplication,
    bridge: ReplicationBridgeSession,
    asset: AssetId,
    /// Whether the last emit reached every client.
    covered: bool,
    /// What each client made of all that it was sent.
    clients: HashMap<ConnectionId, BTreeMap<NetworkScriptKey, Held>>,
    #[cfg(feature = "native-script-replication")]
    beacon: ComponentTypeId,
}

impl Scene {
    fn new() -> Self {
        let mut types = ScriptTypeMap::new();
        let entries = [(HEALTH, "Game.Health"), (ARMOR, "Game.Armor")].map(|(script_type, name)| {
            let mut entry = field_entry();
            entry.type_id = script_type.value();
            types.register(
                script_type,
                name.to_owned(),
                entry.layout_fingerprint,
                CallbackMask::NONE,
            );
            types.register_field_blob(script_type, 4, 4, 4);
            entry
        });
        types.set_required_components(ARMOR, vec![HEALTH]);

        let mut world = World::new();
        acacia_node::ensure_node_runtime(&mut world);
        world.register_component::<NetworkOwner>("NetworkOwner");
        NodeInstanceSource::register(&mut world);
        ScriptReferenceTable::register(&mut world);
        world.insert_resource(types);
        world.insert_resource(FieldMapResource::from_entries(entries.into()));
        world.insert_resource(ManagedScriptStore::new());
        world.insert_resource(NetworkEntityRegistry::new());
        world.register_clone_observer(|world, source, copy| {
            world
                .resource_mut::<ManagedScriptStore>()
                .clone_entity_storage(source, copy);
        });
        #[cfg(feature = "native-script-replication")]
        let beacon = {
            use acacia_script_host::{registry::NativeScriptRegistry, storage::register_script_components};
            let mut scripts = NativeScriptRegistry::new();
            scripts.register_linked(None).unwrap();
            register_script_components(&mut world, &mut scripts).unwrap();
            let beacon = scripts.iter().next().unwrap().component_type_id().unwrap();
            world.insert_resource(NativeScriptReplication::new(std::sync::Arc::new(scripts)).unwrap());
            beacon
        };
        Self {
            catalog: discover_world_script_replication_catalog(&world).unwrap(),
            world,
            server: ServerReplication::new(),
            bridge: bridge_with(&BOTH),
            asset: AssetId::new(),
            covered: false,
            clients: BOTH.map(|peer| (peer, BTreeMap::new())).into(),
            #[cfg(feature = "native-script-replication")]
            beacon,
        }
    }

    fn spawn(&mut self, scripts: &[Script]) -> Entity {
        let entity = self.world.spawn();
        acacia_node::initialize_node(&mut self.world, entity, NodeDimension::General).unwrap();
        for script in scripts {
            self.attach(entity, *script);
        }
        entity
    }

    fn despawn(&mut self, entity: Entity) {
        self.world.resource_mut::<ManagedScriptStore>().remove_entity(entity);
        assert!(self.world.despawn(entity));
    }

    fn attach(&mut self, entity: Entity, script: Script) {
        self.attach_with(entity, script, 0);
    }

    fn attach_with(&mut self, entity: Entity, script: Script, value: u32) {
        match script {
            Script::Managed(script_type) => self.insert(entity, script_type, GCHandle(9), value),
            #[cfg(feature = "native-script-replication")]
            Script::Beacon => self
                .world
                .add_boxed_component_by_id(entity, self.beacon, Box::new(Beacon { value }))
                .unwrap(),
        }
    }

    /// Attaches a managed script. One whose object is still to be made has the
    /// handle zero.
    fn insert(&mut self, entity: Entity, script_type: ScriptTypeId, object: GCHandle, value: u32) {
        let slot = ScriptSlot::new(object, entity_bits(entity), CallbackMask::NONE);
        let fields = value.to_le_bytes().to_vec();
        self.world
            .resource_mut::<ManagedScriptStore>()
            .insert(entity, script_type, ManagedScriptEntry::new(slot, fields), 4)
            .unwrap();
    }

    fn detach(&mut self, entity: Entity, script: Script) {
        match script {
            Script::Managed(script_type) => {
                self.world
                    .resource_mut::<ManagedScriptStore>()
                    .remove(entity, script_type);
            }
            #[cfg(feature = "native-script-replication")]
            Script::Beacon => {
                self.world.remove_component_by_id(entity, self.beacon).unwrap();
            }
        }
    }

    fn reattach(&mut self, entity: Entity, script: Script, value: u32) {
        self.detach(entity, script);
        self.attach_with(entity, script, value);
    }

    /// Copies `node` and the nodes below it, next to it.
    fn copy(&mut self, node: Entity) -> Entity {
        let parent = self.world.get_component::<Parent>(node).map(|parent| parent.0);
        self.world.clone_entity_recursive(node, parent).unwrap()
    }

    fn has(&self, entity: Entity, script: Script) -> bool {
        match script {
            Script::Managed(script_type) => self
                .world
                .resource::<ManagedScriptStore>()
                .contains(entity, script_type),
            #[cfg(feature = "native-script-replication")]
            Script::Beacon => self.world.has_component_by_id(entity, self.beacon),
        }
    }

    fn own(&mut self, entity: Entity, owner: Option<ConnectionId>) {
        match owner {
            Some(owner) => self.world.add_component(entity, NetworkOwner(owner)),
            None => {
                self.world.remove_component::<NetworkOwner>(entity);
            }
        }
    }

    /// Makes `entity` a node of the instance of `root`, below it.
    fn join(&mut self, entity: Entity, root: Entity) {
        self.join_in_place(entity, root);
        if entity != root {
            self.world.set_parent(entity, root);
        }
    }

    /// Makes `entity` a node of the instance of `root`, wherever it is.
    fn join_in_place(&mut self, entity: Entity, root: Entity) {
        for node in [entity, root] {
            let source = NodeInstanceSource {
                asset_id: Some(self.asset),
                source_path: String::new(),
                source_node: uuid::Uuid::from_u128(u128::from(entity_bits(node)) + 1),
                instance_root: root,
            };
            self.world.add_component(node, source);
        }
    }

    fn leave(&mut self, entity: Entity) {
        self.world.remove_component::<NodeInstanceSource>(entity);
    }

    /// Puts `entity` and the nodes below it in the role `name`, or takes its
    /// own role away.
    fn limit(&mut self, entity: Entity, name: Option<&str>) {
        match name {
            Some(name) => self.world.add_component(entity, role(name)),
            None => {
                self.world.remove_component::<NodeRole>(entity);
            }
        }
    }

    /// Whether only the games of one role have `entity`: it or a node above it
    /// says so.
    fn is_limited(&self, entity: Entity) -> bool {
        let parent = |node: &Entity| self.world.get_component::<Parent>(*node).map(|parent| parent.0);
        std::iter::successors(Some(entity), parent).any(|node| {
            let own = self.world.get_component::<NodeRole>(node);
            own.is_some_and(|own| *own != NodeRole::default())
        })
    }

    fn root_of(&self, entity: Entity) -> Option<Entity> {
        self.world
            .get_component::<NodeInstanceSource>(entity)
            .map(|source| source.instance_root)
    }

    fn id(&self, entity: Entity) -> Option<NetworkEntityId> {
        self.world.resource::<NetworkEntityRegistry>().id_for(entity)
    }

    fn key(&self, entity: Entity, script: Script) -> NetworkScriptKey {
        let script_type_id = match script {
            Script::Managed(script_type) => script_type.value(),
            #[cfg(feature = "native-script-replication")]
            Script::Beacon => {
                let scripts = self.world.resource::<NativeScriptReplication>();
                scripts.registry.iter().next().unwrap().type_id().value()
            }
        };
        NetworkScriptKey::new(self.id(entity).unwrap(), script_type_id).unwrap()
    }

    /// Leaves no room for a batch to `peer` until the next emit is over.
    fn block(&self, peer: ConnectionId) {
        self.leave_room(peer, 0);
    }

    /// Leaves room for so many batches to `peer` until the next emit is over.
    fn leave_room(&self, peer: ConnectionId, batches: usize) {
        for _ in batches..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            self.bridge.enqueue_outbound(peer, vec![0]).unwrap();
        }
    }

    fn emit(&mut self, ready: &[ConnectionId]) -> Result<Sent, ServerReplicationError> {
        self.emit_after(ready, false)
    }

    fn emit_after(
        &mut self,
        ready: &[ConnectionId],
        full_resync_required: bool,
    ) -> Result<Sent, ServerReplicationError> {
        let mutations = ScriptMutationBatch {
            full_resync_required,
            ..ScriptMutationBatch::default()
        };
        let emission = self
            .server
            .emit(&mut self.world, &self.catalog, ready, &self.bridge, &mutations);
        let mut sent = drain_snapshot_batches(&self.bridge);
        sent.sort_by_key(|(peer, _)| peer.0);
        self.receive(&sent);
        self.check();
        let emission = emission?;
        assert!(emission.terminal_failures().is_empty());
        self.covered = emission.journal_covered();
        Ok(sent)
    }

    /// Follows on each client what it was sent. A script that the client has is
    /// written in place.
    fn receive(&mut self, sent: &Sent) {
        for (peer, batch) in sent {
            let held = self.clients.get_mut(peer).unwrap();
            held.retain(|key, _| !batch.despawns().contains(&key.entity()) && !batch.removed_scripts().contains(key));
            let current = &self.server.kept.as_ref().unwrap().current;
            for encoded in batch.scripts() {
                let script = decode_script_snapshot(&self.catalog, encoded).unwrap();
                let key = NetworkScriptKey::new(script.entity(), script.script_type_id()).unwrap();
                let [field] = script.fields() else {
                    panic!("every script has one field");
                };
                let made = held
                    .entry(key)
                    .or_insert_with(|| (current.scripts[&key].insertion, Vec::new()));
                made.1 = field.bytes().to_vec();
            }
        }
        for (peer, held) in &mut self.clients {
            if !self.server.peers.contains_key(peer) {
                held.clear();
            }
        }
    }

    fn value(&self, key: NetworkScriptKey, runtime: RuntimeScriptStorage) -> Vec<u8> {
        let script_type = ScriptTypeId::from_raw_unchecked(key.script_type_id());
        if let Some(managed) = self
            .world
            .resource::<ManagedScriptStore>()
            .get(runtime.entity, script_type)
        {
            return managed.fixed_fields().to_vec();
        }
        #[cfg(feature = "native-script-replication")]
        {
            let world = acacia_ecs::WorldAccess::from_shared(&self.world);
            let beacon = acacia_script_host::access::read_component::<Beacon>(world, runtime.entity, self.beacon);
            beacon.unwrap().value.to_le_bytes().to_vec()
        }
        #[cfg(not(feature = "native-script-replication"))]
        panic!("{key:?} is not attached")
    }

    /// Compares the kept scripts with those that a new state reads from the
    /// world, and the replicated entities with what the world says of each.
    fn check(&mut self) {
        let registered = self.world.resource::<NetworkEntityRegistry>().state();
        let mut rebuilt = KeptScripts::new(&self.world, &self.catalog).unwrap();
        let update = rebuilt.update(&mut self.world, &self.catalog, &mut ServerEmitWork::default());
        let Some(kept) = &self.server.kept else {
            assert!(update.is_err(), "an emit that read the world keeps what it read");
            return;
        };
        update.unwrap();
        assert_eq!(kept.current.entities, rebuilt.current.entities);
        assert_eq!(kept.current.scripts, rebuilt.current.scripts);
        assert!(
            kept.current
                .unsent_scripts
                .iter()
                .all(|key| kept.current.scripts.contains_key(key))
        );
        assert_eq!(kept.current.node_groups, rebuilt.current.node_groups);
        assert_eq!(self.world.resource::<NetworkEntityRegistry>().state(), registered);

        let mut nodes = self.world.entities().collect::<Vec<_>>();
        nodes.retain(|entity| !self.is_limited(*entity));
        let scripted = |entity: &Entity| SCRIPTS.iter().any(|script| self.has(*entity, *script));
        let roots = nodes
            .iter()
            .filter(|entity| scripted(entity))
            .filter_map(|entity| self.root_of(*entity))
            .collect::<BTreeSet<_>>();
        let replicated = nodes
            .iter()
            .filter(|entity| scripted(entity) || self.root_of(**entity).is_some_and(|root| roots.contains(&root)))
            .copied()
            .collect::<BTreeSet<_>>();
        let current = kept.current.entities.values();
        assert_eq!(
            current.map(|current| current.entity).collect::<BTreeSet<_>>(),
            replicated
        );
        self.check_spawn_groups(&kept.current, None);
        for known in kept.current.entities.keys() {
            self.check_spawn_groups(&kept.current, Some(*known));
        }
    }

    /// Asserts that a client without any node, or with one, can make the groups
    /// that it is given one after the other.
    fn check_spawn_groups(&self, current: &CurrentScripts, known: Option<NetworkEntityId>) {
        let ids = self.world.resource::<NetworkEntityRegistry>();
        let mut waiting = current.entities.keys().copied().collect::<BTreeSet<_>>();
        waiting.retain(|id| Some(*id) != known);
        let spawns = waiting.iter().copied().collect::<Vec<_>>();
        for (root, members) in ordered_spawn_groups(&self.world, current, &spawns).unwrap() {
            assert!(members.contains(&root));
            assert!(members.iter().all(|id| waiting.remove(id)));
            let mut places = BTreeSet::new();
            for id in members {
                let entity = current.entities[&id].entity;
                let parent = self.world.get_component::<Parent>(entity);
                let parent = parent.and_then(|parent| ids.id_for(parent.0));
                assert!(parent.is_none_or(|parent| !waiting.contains(&parent)));
                let source = self.world.get_component::<NodeInstanceSource>(entity);
                assert!(places.insert(source.map(|source| source.source_node)));
            }
        }
        assert!(waiting.is_empty());
    }

    /// Asserts that every client has exactly what the server keeps.
    fn assert_sent(&self) {
        assert_retained_counts(&self.server);
        let current = &self.server.kept.as_ref().unwrap().current;
        let owners = current.entities.iter().map(|(id, current)| (*id, current.owner));
        let scripts = current
            .scripts
            .iter()
            .map(|(key, runtime)| (*key, (runtime.insertion, self.value(*key, *runtime))))
            .collect::<BTreeMap<_, _>>();
        for peer in BOTH {
            let baseline = &self.server.peers[&peer];
            assert!(baseline.known_entities.iter().eq(current.entities.keys()));
            assert!(baseline.scripts.keys().eq(current.scripts.keys()));
            assert_eq!(self.clients[&peer], scripts);
            assert_eq!(baseline.owners, owners.clone().collect());
        }
    }
}

fn owners(sent: &Sent) -> Vec<(ConnectionId, &[NetworkEntityOwner])> {
    sent.iter().map(|(peer, batch)| (*peer, batch.owners())).collect()
}

/// The scripts that `peer` lost and those that it was sent, by batch.
fn scripts_sent(scene: &Scene, sent: &Sent, peer: ConnectionId) -> Vec<(Vec<NetworkScriptKey>, Vec<NetworkScriptKey>)> {
    sent.iter()
        .filter(|(to, _)| *to == peer)
        .map(|(_, batch)| (batch.removed_scripts().to_vec(), snapshot_keys(&scene.catalog, batch)))
        .collect()
}

#[test]
fn a_changed_script_is_told_apart_from_a_changed_membership() {
    let mut scene = Scene::new();
    let entity = scene.spawn(&[Script::Managed(HEALTH), Script::Managed(ARMOR)]);
    scene.spawn(&[Script::Managed(HEALTH)]);
    let id = |scene: &Scene| scene.id(entity).unwrap();
    let work = |scene: &Scene| {
        let work = scene.server.last_emit_work;
        (
            work.membership_changes,
            work.script_changes,
            work.managed_scripts_compared,
        )
    };
    scene.emit(&BOTH).unwrap();
    assert_eq!(work(&scene), (1, 3, 3));
    scene.assert_sent();

    scene.detach(entity, Script::Managed(ARMOR));
    let sent = scene.emit(&BOTH).unwrap();
    assert_eq!(work(&scene), (1, 1, 2));
    let removed = NetworkScriptKey::new(id(&scene), ARMOR.value()).unwrap();
    assert!(sent.iter().all(|(_, batch)| batch.removed_scripts() == [removed]));
    scene.assert_sent();

    scene.attach(entity, Script::Managed(ARMOR));
    let sent = scene.emit(&BOTH).unwrap();
    assert_eq!(work(&scene), (1, 1, 3));
    assert!(
        sent.iter()
            .all(|(_, batch)| snapshot_keys(&scene.catalog, batch) == [removed])
    );
    scene.assert_sent();

    scene.detach(entity, Script::Managed(ARMOR));
    scene.attach(entity, Script::Managed(ARMOR));
    scene.emit(&BOTH).unwrap();
    assert_eq!(work(&scene), (0, 1, 3));
    scene.emit(&BOTH).unwrap();
    assert_eq!(work(&scene), (0, 0, 0));
}

#[test]
fn a_script_attached_again_is_taken_from_each_client_and_sent_whole() {
    for script in SCRIPTS {
        for full_resync_required in [false, true] {
            let mut scene = Scene::new();
            let entity = scene.spawn(SCRIPTS);
            scene.emit(&BOTH).unwrap();

            scene.reattach(entity, *script, 7);
            let sent = scene.emit_after(&BOTH, full_resync_required).unwrap();
            let key = scene.key(entity, *script);
            for peer in BOTH {
                let whole = [(vec![key], Vec::new()), (Vec::new(), vec![key])];
                assert_eq!(scripts_sent(&scene, &sent, peer), whole, "{script:?}");
            }
            scene.assert_sent();
            assert!(scene.emit(&BOTH).unwrap().is_empty());
            assert_eq!(scene.server.last_emit_work.fast_path_peers, 2);
        }
    }
}

#[test]
fn a_client_without_room_gets_a_script_attached_again_later() {
    for room in [0, 1] {
        let mut scene = Scene::new();
        let entity = scene.spawn(&[Script::Managed(HEALTH)]);
        scene.emit(&BOTH).unwrap();
        let key = scene.key(entity, Script::Managed(HEALTH));
        let whole = [(vec![key], Vec::new()), (Vec::new(), vec![key])];

        scene.reattach(entity, Script::Managed(HEALTH), 7);
        scene.leave_room(SECOND, room);
        let sent = scene.emit(&BOTH).unwrap();
        assert!(!scene.covered);
        assert_eq!(scripts_sent(&scene, &sent, FIRST), whole);
        assert_eq!(scripts_sent(&scene, &sent, SECOND), whole[..room]);

        let sent = scene.emit(&BOTH).unwrap();
        assert!(scene.covered);
        assert!(scripts_sent(&scene, &sent, FIRST).is_empty());
        assert_eq!(scripts_sent(&scene, &sent, SECOND), whole[room..]);
        scene.assert_sent();
        assert!(scene.emit(&BOTH).unwrap().is_empty());
    }
}

#[test]
fn a_script_attached_again_is_sent_only_where_it_is_seen() {
    let mut scene = Scene::new();
    let entity = scene.spawn(&[Script::Managed(HEALTH)]);
    let mut tracker = InterestTracker::new(InterestConfig::new(10.0));
    tracker.track_entity(entity, Vec3::ZERO);
    for peer in BOTH {
        tracker.add_client(peer);
    }
    scene.world.insert_resource(tracker);
    let look_from = |scene: &mut Scene, origins: [Vec3; 2]| {
        let mut tracker = scene.world.remove_resource::<InterestTracker>().unwrap();
        for (peer, origin) in BOTH.into_iter().zip(origins) {
            tracker.set_view_origin(peer, origin);
        }
        tracker.tick(&World::new());
        scene.world.insert_resource(tracker);
    };
    let far = Vec3::splat(100.0);
    look_from(&mut scene, [Vec3::ZERO, far]);
    scene.emit(&BOTH).unwrap();
    let id = scene.id(entity).unwrap();
    let key = scene.key(entity, Script::Managed(HEALTH));

    scene.reattach(entity, Script::Managed(HEALTH), 7);
    let sent = scene.emit(&BOTH).unwrap();
    assert_eq!(scripts_sent(&scene, &sent, FIRST).len(), 2);
    assert!(scripts_sent(&scene, &sent, SECOND).is_empty());

    look_from(&mut scene, [far, Vec3::ZERO]);
    scene.reattach(entity, Script::Managed(HEALTH), 8);
    let sent = scene.emit(&BOTH).unwrap();
    let [(FIRST, left), (SECOND, entered)] = &sent[..] else {
        panic!("one client loses the node and the other gets it: {sent:?}");
    };
    assert_eq!(left.despawns(), [id]);
    assert!(left.removed_scripts().is_empty() && left.scripts().is_empty());
    assert_eq!(entered.spawns(), [id]);
    assert_eq!(snapshot_keys(&scene.catalog, entered), [key]);
    assert_eq!(scene.clients[&SECOND][&key].1, 8u32.to_le_bytes());
    assert!(scene.clients[&FIRST].is_empty());
}

/// A copied node and a hot reload have the values of a script before its object.
#[test]
fn a_script_stays_with_the_clients_when_it_gets_another_object() {
    let mut scene = Scene::new();
    let entity = scene.spawn(&[]);
    scene.insert(entity, HEALTH, GCHandle(0), 3);
    scene.emit(&BOTH).unwrap();
    let slot = ScriptSlot::new(GCHandle(9), entity_bits(entity), CallbackMask::NONE);
    let give_object: [fn(&mut ManagedScriptStore, Entity, ScriptSlot); 2] = [
        |store, entity, slot| assert!(store.adopt_neutralized(entity, HEALTH, slot, 4).unwrap()),
        |store, entity, _| assert!(store.neutralize(entity, HEALTH).is_some()),
    ];
    for give_object in give_object {
        give_object(&mut scene.world.resource_mut::<ManagedScriptStore>(), entity, slot);
        assert!(scene.emit(&BOTH).unwrap().is_empty());
        assert_eq!(scene.server.last_emit_work.script_changes, 1);
        scene.assert_sent();
    }

    scene.detach(entity, Script::Managed(HEALTH));
    scene.insert(entity, HEALTH, GCHandle(0), 4);
    let sent = scene.emit(&BOTH).unwrap();
    assert_eq!(sent.len(), 2 * BOTH.len());
    scene.assert_sent();
}

#[cfg(feature = "native-script-replication")]
#[test]
fn a_tick_with_few_changes_does_not_walk_the_scripts() {
    let mut scene = Scene::new();
    let entities = [(); 100].map(|()| scene.spawn(&[Script::Beacon]));
    scene.attach(entities[0], Script::Managed(HEALTH));
    let work = |scene: &Scene| {
        let work = scene.server.last_emit_work;
        (
            work.script_changes,
            work.managed_scripts_compared,
            work.column_holders_walked,
        )
    };
    scene.emit(&BOTH).unwrap();
    assert_eq!(work(&scene), (101, 1, 0));

    scene.spawn(&[Script::Beacon]);
    scene.despawn(entities[7]);
    scene.own(entities[8], Some(FIRST));
    scene.emit(&BOTH).unwrap();
    assert_eq!(work(&scene), (2, 0, 0));
    scene.assert_sent();

    scene.detach(entities[9], Script::Beacon);
    scene.emit(&BOTH).unwrap();
    assert_eq!(work(&scene), (1, 0, 100));
    scene.assert_sent();

    scene.emit(&BOTH).unwrap();
    assert_eq!(work(&scene), (0, 0, 0));
    assert_eq!(scene.server.last_emit_work.fast_path_peers, 2);
}

#[cfg(feature = "native-script-replication")]
#[test]
fn a_managed_script_of_a_native_type_is_refused() {
    let mut scene = Scene::new();
    let entity = scene.spawn(&[Script::Beacon]);
    let native = {
        let scripts = scene.world.resource::<NativeScriptReplication>();
        scripts.registry.iter().next().unwrap().type_id()
    };
    scene.attach(entity, Script::Managed(native));
    let refused = ServerReplicationError::DuplicateAttachedScript {
        entity,
        script_type_id: native.value(),
    };
    assert_eq!(scene.emit(&BOTH).err(), Some(refused));
    scene.detach(entity, Script::Managed(native));
    scene.emit(&BOTH).unwrap();
    scene.assert_sent();
}

#[test]
fn an_emit_that_cannot_read_the_scripts_leaves_them_to_the_next_one() {
    let mut scene = Scene::new();
    let entity = scene.spawn(&[Script::Managed(HEALTH), Script::Managed(ARMOR)]);
    let other = scene.spawn(&[Script::Managed(HEALTH)]);
    let gone = scene.spawn(&[Script::Managed(HEALTH)]);
    scene.emit(&BOTH).unwrap();

    scene.detach(entity, Script::Managed(HEALTH));
    scene.despawn(gone);
    scene.own(other, Some(FIRST));
    let joined = scene.spawn(&[Script::Managed(HEALTH)]);
    let refused = || ServerReplicationError::MissingLiveRequiredScript {
        entity,
        script_type_id: ARMOR.value(),
        required_type_id: HEALTH.value(),
    };
    for _ in 0..2 {
        assert_eq!(scene.emit(&BOTH).err(), Some(refused()));
        assert!(scene.server.kept.is_none());
    }

    scene.attach(entity, Script::Managed(HEALTH));
    let sent = scene.emit(&BOTH).unwrap();
    assert!(scene.covered);
    let joined = scene.id(joined).unwrap();
    let health = scene.key(entity, Script::Managed(HEALTH));
    for peer in BOTH {
        let batches = sent.iter().filter(|(to, _)| *to == peer).map(|(_, batch)| batch);
        let spawned = batches.clone().flat_map(SnapshotBatch::spawns);
        assert_eq!(spawned.collect::<Vec<_>>(), [&joined]);
        let removed = batches.flat_map(SnapshotBatch::removed_scripts);
        assert_eq!(removed.collect::<Vec<_>>(), [&health]);
    }
    scene.assert_sent();
}

#[test]
fn an_emit_that_cannot_send_what_it_read_leaves_it_to_the_next_one() {
    let mut scene = Scene::new();
    let [owned, removed] = [(); 2].map(|()| scene.spawn(&[Script::Managed(HEALTH)]));
    scene.emit(&BOTH).unwrap();

    scene.own(owned, Some(FIRST));
    scene.detach(removed, Script::Managed(HEALTH));
    let root = scene.spawn(&[Script::Managed(HEALTH)]);
    scene.join(root, root);
    let name_source = |scene: &mut Scene, name| {
        let mut source = scene.world.get_component_mut::<NodeInstanceSource>(root).unwrap();
        std::mem::replace(&mut source.source_node, name)
    };
    let name = name_source(&mut scene, uuid::Uuid::nil());
    let refused = ServerReplicationError::Wire(ReplicationWireError::InvalidNodeSource);
    assert_eq!(scene.emit(&BOTH).err(), Some(refused));
    assert!(scene.server.kept.is_some());

    name_source(&mut scene, name);
    scene.emit(&BOTH).unwrap();
    assert_eq!(scene.server.last_emit_work.script_changes, 0);
    scene.assert_sent();
}

#[test]
fn an_emit_reads_everything_after_another_writer_of_the_registry() {
    let mut scene = Scene::new();
    let entity = scene.spawn(&[Script::Managed(HEALTH)]);
    scene.emit(&BOTH).unwrap();
    let before = scene.id(entity).unwrap();
    scene
        .world
        .resource_mut::<NetworkEntityRegistry>()
        .reconcile([])
        .unwrap();
    let sent = scene.emit(&BOTH).unwrap();
    let after = scene.id(entity).unwrap();
    assert!(after > before);
    assert!(
        sent.iter()
            .all(|(_, batch)| batch.despawns() == [before] && batch.spawns() == [after])
    );
    scene.assert_sent();
}

#[test]
fn an_owner_is_sent_to_each_client_that_does_not_have_it() {
    let mut scene = Scene::new();
    let entity = scene.spawn(&[Script::Managed(HEALTH)]);
    scene.spawn(&[Script::Managed(HEALTH)]);
    scene.emit(&BOTH).unwrap();
    let id = scene.id(entity).unwrap();
    let owned_by = |owner| [NetworkEntityOwner::new(id, Some(owner)).unwrap()];

    scene.own(entity, Some(FIRST));
    scene.block(SECOND);
    let sent = scene.emit(&BOTH).unwrap();
    assert!(!scene.covered);
    assert_eq!(owners(&sent), [(FIRST, &owned_by(FIRST)[..])]);
    let sent = scene.emit(&BOTH).unwrap();
    assert!(scene.covered);
    assert_eq!(owners(&sent), [(SECOND, &owned_by(FIRST)[..])]);
    assert!(scene.emit(&BOTH).unwrap().is_empty());
    assert_eq!(scene.server.last_emit_work.fast_path_peers, 2);

    for owner in [None, Some(FIRST)] {
        scene.own(entity, owner);
        for peer in BOTH {
            scene.block(peer);
        }
        scene.emit(&BOTH).unwrap();
    }
    assert!(scene.emit(&BOTH).unwrap().is_empty());

    scene.own(entity, Some(SECOND));
    let sent = scene.emit_after(&BOTH, true).unwrap();
    let owned = owned_by(SECOND);
    assert_eq!(owners(&sent), BOTH.map(|peer| (peer, &owned[..])));

    scene.own(entity, None);
    assert!(scene.emit(&[]).unwrap().is_empty());
    assert!(scene.server.kept.as_ref().unwrap().current.unsent_owners.is_empty());
    scene.emit(&BOTH).unwrap();
    scene.assert_sent();
}

#[test]
fn an_instance_is_replicated_as_long_as_one_of_its_nodes_has_a_script() {
    let mut scene = Scene::new();
    let [root, child, late, lone] = [(); 4].map(|()| scene.spawn(&[]));
    scene.join(child, root);
    scene.emit(&[]).unwrap();
    assert_eq!([root, child].map(|entity| scene.id(entity)), [None; 2]);
    let changed = |scene: &Scene| scene.server.last_emit_work.membership_changes == 1;

    scene.attach(child, Script::Managed(HEALTH));
    scene.emit(&[]).unwrap();
    let [root_id, child_id] = [root, child].map(|entity| scene.id(entity).unwrap());
    let current = |scene: &Scene| {
        let current = &scene.server.kept.as_ref().unwrap().current;
        let groups = current.node_groups.values().cloned().collect::<Vec<_>>();
        let ids = scene.world.resource::<NetworkEntityRegistry>();
        (current.spawn_root(&ids, child_id), groups)
    };
    assert_eq!(current(&scene), (root_id, vec![BTreeSet::from([root_id, child_id])]));

    scene.join(late, root);
    scene.emit(&[]).unwrap();
    let late_id = scene.id(late).unwrap();
    assert!(changed(&scene));
    assert_eq!(
        current(&scene),
        (root_id, vec![BTreeSet::from([root_id, child_id, late_id])])
    );

    scene.attach(late, Script::Managed(HEALTH));
    scene.emit(&[]).unwrap();
    scene.leave(child);
    scene.emit(&[]).unwrap();
    assert!(changed(&scene));
    assert_eq!(current(&scene), (child_id, vec![BTreeSet::from([root_id, late_id])]));

    scene.detach(late, Script::Managed(HEALTH));
    scene.join(late, lone);
    scene.emit(&[]).unwrap();
    assert!(changed(&scene));
    assert_eq!(current(&scene), (child_id, Vec::new()));
    assert_eq!([root, late, lone].map(|entity| scene.id(entity)), [None; 3]);
    scene.emit(&BOTH).unwrap();
    scene.assert_sent();
}

#[test]
fn a_replicated_instance_has_one_asset_and_a_root_of_its_own() {
    let mut scene = Scene::new();
    let [root, child, other] = [(); 3].map(|()| scene.spawn(&[Script::Managed(HEALTH)]));
    scene.join(child, root);
    scene.emit(&BOTH).unwrap();

    let refused = || ServerReplicationError::InvalidNodeInstance { root };
    let break_instance: [fn(&mut Scene, Entity, Entity, Entity); 4] = [
        |scene, root, _, _| scene.leave(root),
        |scene, root, _, other| scene.join(root, other),
        |scene, _, child, _| {
            let mut source = scene.world.get_component_mut::<NodeInstanceSource>(child).unwrap();
            source.asset_id = Some(AssetId::new());
        },
        |scene, root, _, _| {
            let mut source = scene.world.get_component_mut::<NodeInstanceSource>(root).unwrap();
            source.asset_id = None;
        },
    ];
    for break_instance in break_instance {
        break_instance(&mut scene, root, child, other);
        assert_eq!(scene.emit(&BOTH).err(), Some(refused()));
        scene.join(child, root);
        scene.leave(other);
        scene.emit(&BOTH).unwrap();
        scene.assert_sent();
    }
}

#[test]
fn a_node_without_an_asset_is_replicated_alone() {
    let mut scene = Scene::new();
    let [root, child] = [(); 2].map(|()| scene.spawn(&[]));
    scene.attach(child, Script::Managed(HEALTH));
    scene.world.add_component(
        child,
        NodeInstanceSource {
            asset_id: None,
            source_path: String::new(),
            source_node: uuid::Uuid::nil(),
            instance_root: root,
        },
    );
    let mut server = ServerReplication::new();
    server
        .emit(
            &mut scene.world,
            &scene.catalog,
            &[],
            &scene.bridge,
            &ScriptMutationBatch::default(),
        )
        .unwrap();
    assert_eq!(scene.id(root), None);
    let id = scene.id(child).unwrap();
    let current = &server.kept.as_ref().unwrap().current;
    let ids = scene.world.resource::<NetworkEntityRegistry>();
    assert_eq!(current.spawn_root(&ids, id), id);
    assert!(current.node_groups.is_empty());
}

#[test]
fn references_lose_their_identities_with_their_table() {
    let mut scene = Scene::new();
    let entity = scene.spawn(&[Script::Managed(HEALTH), Script::Managed(ARMOR)]);
    let schema = scene.world.resource::<FieldMapResource>().reference_schema();
    let table = || ScriptReferenceTable::new(schema.clone());
    scene.world.add_component(entity, table());
    scene.emit(&BOTH).unwrap();
    let id = scene.id(entity).unwrap();
    let identify = |scene: &mut Scene| {
        let owner = scene
            .world
            .get_component::<ScriptReferenceTable>(entity)
            .unwrap()
            .owner();
        let identities = &mut scene.server.reference_identities;
        identities
            .network_id_for(id, owner, ReferenceId::new(1).unwrap())
            .unwrap();
        assert_eq!(identities.total_assignments, 1);
    };
    let left = |scene: &Scene| scene.server.reference_identities.total_assignments;

    identify(&mut scene);
    scene.emit(&BOTH).unwrap();
    assert_eq!(left(&scene), 1);
    scene.world.add_component(entity, table());
    scene.emit(&BOTH).unwrap();
    assert_eq!(left(&scene), 0);

    identify(&mut scene);
    scene.world.remove_component::<ScriptReferenceTable>(entity);
    scene.emit(&BOTH).unwrap();
    assert_eq!(left(&scene), 0);

    scene.world.add_component(entity, table());
    scene.emit(&BOTH).unwrap();
    identify(&mut scene);
    scene.detach(entity, Script::Managed(HEALTH));
    assert!(scene.emit(&BOTH).is_err());
    scene.world.remove_component::<ScriptReferenceTable>(entity);
    scene.attach(entity, Script::Managed(HEALTH));
    scene.emit(&BOTH).unwrap();
    assert_eq!(left(&scene), 0);
}
