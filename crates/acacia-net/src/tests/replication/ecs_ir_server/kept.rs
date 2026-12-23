use super::*;
use crate::authority::NetworkOwner;
#[cfg(feature = "native-script-replication")]
use crate::replication::script::NativeScriptReplication;
use crate::replication::script::discover_world_script_replication_catalog;
use crate::replication::{EcsIrEntityOwner, EcsIrWireError};
use acacia_core::AssetId;
#[cfg(feature = "native-script-replication")]
use acacia_core::ComponentTypeId;
use acacia_node::{NodeDimension, NodeInstanceSource};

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

type Sent = Vec<(ConnectionId, EcsIrSnapshotBatch)>;

/// A server with the clients [`BOTH`], and a world of nodes.
struct Scene {
    world: World,
    catalog: ScriptReplicationCatalog,
    server: EcsIrServerReplication,
    bridge: ReplicationBridgeSession,
    asset: AssetId,
    /// Whether the last emit reached every client.
    covered: bool,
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
            server: EcsIrServerReplication::new(),
            bridge: bridge_with(&BOTH),
            asset: AssetId::new(),
            covered: false,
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
        match script {
            Script::Managed(script_type) => {
                let slot = ScriptSlot::new(GCHandle(9), entity_bits(entity), CallbackMask::NONE);
                self.world
                    .resource_mut::<ManagedScriptStore>()
                    .insert(entity, script_type, ManagedScriptEntry::new(slot, vec![0; 4]), 4)
                    .unwrap();
            }
            #[cfg(feature = "native-script-replication")]
            Script::Beacon => self
                .world
                .add_boxed_component_by_id(entity, self.beacon, Box::new(Beacon::default()))
                .unwrap(),
        }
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

    /// Makes `entity` a node of the instance of `root`.
    fn join(&mut self, entity: Entity, root: Entity) {
        for node in [entity, root] {
            let source = NodeInstanceSource {
                asset_id: Some(self.asset),
                source_path: String::new(),
                source_node: uuid::Uuid::from_u128(u128::from(entity_bits(node)) + 1),
                instance_root: root,
            };
            self.world.add_component(node, source);
        }
        if entity != root {
            self.world.set_parent(entity, root);
        }
    }

    fn leave(&mut self, entity: Entity) {
        self.world.remove_component::<NodeInstanceSource>(entity);
    }

    fn root_of(&self, entity: Entity) -> Option<Entity> {
        self.world
            .get_component::<NodeInstanceSource>(entity)
            .map(|source| source.instance_root)
    }

    fn id(&self, entity: Entity) -> Option<NetworkEntityId> {
        self.world.resource::<NetworkEntityRegistry>().id_for(entity)
    }

    /// Leaves no room for a batch to `peer` until the next emit is over.
    fn block(&self, peer: ConnectionId) {
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            self.bridge.enqueue_outbound(peer, vec![0]).unwrap();
        }
    }

    fn emit(&mut self, ready: &[ConnectionId]) -> Result<Sent, EcsIrServerError> {
        self.emit_after(ready, false)
    }

    fn emit_after(&mut self, ready: &[ConnectionId], full_resync_required: bool) -> Result<Sent, EcsIrServerError> {
        let mutations = ScriptMutationBatch {
            full_resync_required,
            ..ScriptMutationBatch::default()
        };
        let emission = self
            .server
            .emit(&mut self.world, &self.catalog, ready, &self.bridge, &mutations);
        let mut sent = drain_snapshot_batches(&self.bridge);
        sent.sort_by_key(|(peer, _)| peer.0);
        self.check();
        self.covered = emission?.journal_covered();
        Ok(sent)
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
        assert_eq!(kept.current.node_groups, rebuilt.current.node_groups);
        assert_eq!(self.world.resource::<NetworkEntityRegistry>().state(), registered);

        let nodes = self.world.entities().collect::<Vec<_>>();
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
    }

    /// Asserts that every client has exactly what the server keeps.
    fn assert_sent(&self) {
        assert_retained_counts(&self.server);
        let current = &self.server.kept.as_ref().unwrap().current;
        let owners = current.entities.iter().map(|(id, current)| (*id, current.owner));
        for peer in BOTH {
            let baseline = &self.server.peers[&peer];
            assert!(baseline.known_entities.iter().eq(current.entities.keys()));
            assert!(baseline.scripts.keys().eq(current.scripts.keys()));
            assert_eq!(baseline.owners, owners.clone().collect());
        }
    }
}

fn owners(sent: &Sent) -> Vec<(ConnectionId, &[EcsIrEntityOwner])> {
    sent.iter().map(|(peer, batch)| (*peer, batch.owners())).collect()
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
    let removed = EcsIrScriptKey::new(id(&scene), ARMOR.value()).unwrap();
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
    let refused = EcsIrServerError::DuplicateAttachedScript {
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
    let refused = || EcsIrServerError::MissingLiveRequiredScript {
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
    assert!(sent.iter().all(|(_, batch)| batch.spawns() == [joined]));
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
        let source = scene.world.get_component_mut::<NodeInstanceSource>(root).unwrap();
        std::mem::replace(&mut source.source_node, name)
    };
    let name = name_source(&mut scene, uuid::Uuid::nil());
    let refused = EcsIrServerError::Wire(EcsIrWireError::InvalidNodeSource);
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
    let owned_by = |owner| [EcsIrEntityOwner::new(id, Some(owner)).unwrap()];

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
        (current.spawn_root(child_id), groups)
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

    let refused = || EcsIrServerError::InvalidNodeInstance { root };
    let break_instance: [fn(&mut Scene, Entity, Entity, Entity); 4] = [
        |scene, root, _, _| scene.leave(root),
        |scene, root, _, other| scene.join(root, other),
        |scene, _, child, _| {
            let source = scene.world.get_component_mut::<NodeInstanceSource>(child).unwrap();
            source.asset_id = Some(AssetId::new());
        },
        |scene, root, _, _| {
            let source = scene.world.get_component_mut::<NodeInstanceSource>(root).unwrap();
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
    let mut server = EcsIrServerReplication::new();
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
    assert_eq!(current.spawn_root(id), id);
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

#[cfg(not(target_arch = "wasm32"))]
mod proptest_tests {
    use proptest::prelude::*;

    use super::*;

    const SLOTS: usize = 6;

    #[derive(Clone, Copy, Debug)]
    enum Edit {
        /// Despawns the entity of the slot, and spawns another one if set.
        Replace(usize, bool),
        /// Attaches a script and what it requires. One that is there is removed first.
        Attach(usize, usize),
        Detach(usize, usize),
        Own(usize, Option<ConnectionId>),
        Join(usize, usize),
        Leave(usize),
        Parent(usize, usize),
        Tick(Tick),
    }

    #[derive(Clone, Copy, Debug)]
    struct Tick {
        ready: &'static [ConnectionId],
        blocked: Option<ConnectionId>,
        /// Whether the world drops its record of the despawned entities first.
        lapsed: bool,
        /// Whether the edits can leave scripts or instances that are refused.
        broken: bool,
    }

    fn edit() -> impl Strategy<Value = Edit> {
        let slot = || 0..SLOTS;
        let pair = || (slot(), slot()).prop_map(|(a, b)| (a.max(b), a.min(b)));
        let peer = || prop_oneof![Just(None), Just(Some(FIRST)), Just(Some(SECOND))];
        let ready = prop_oneof![
            1 => Just(&[][..]),
            1 => Just(&BOTH[..1]),
            3 => Just(&BOTH[..]),
        ];
        let tick = (ready, peer(), any::<bool>(), prop::bool::weighted(0.15));
        prop_oneof![
            2 => (slot(), prop::bool::weighted(0.8)).prop_map(|(slot, spawn)| Edit::Replace(slot, spawn)),
            4 => (slot(), 0..SCRIPTS.len()).prop_map(|(slot, script)| Edit::Attach(slot, script)),
            3 => (slot(), 0..SCRIPTS.len()).prop_map(|(slot, script)| Edit::Detach(slot, script)),
            2 => (slot(), peer()).prop_map(|(slot, owner)| Edit::Own(slot, owner)),
            3 => pair().prop_map(|(slot, root)| Edit::Join(slot, root)),
            1 => slot().prop_map(Edit::Leave),
            1 => pair().prop_map(|(child, parent)| Edit::Parent(child, parent)),
            6 => tick.prop_map(|(ready, blocked, lapsed, broken)| {
                Edit::Tick(Tick { ready, blocked, lapsed, broken })
            }),
        ]
    }

    /// A [`Scene`] whose entities the edits name by their slot.
    struct Edited {
        scene: Scene,
        slots: [Option<Entity>; SLOTS],
    }

    impl Edited {
        fn apply(&mut self, edit: Edit) {
            let Self { scene, slots } = self;
            match edit {
                Edit::Replace(slot, spawn) => {
                    if let Some(entity) = slots[slot].take() {
                        scene.despawn(entity);
                    }
                    slots[slot] = spawn.then(|| scene.spawn(&[]));
                }
                Edit::Attach(slot, script) => {
                    let Some(entity) = slots[slot] else { return };
                    if matches!(SCRIPTS[script], Script::Managed(ARMOR)) && !scene.has(entity, SCRIPTS[0]) {
                        scene.attach(entity, SCRIPTS[0]);
                    }
                    scene.detach(entity, SCRIPTS[script]);
                    scene.attach(entity, SCRIPTS[script]);
                }
                Edit::Detach(slot, script) => {
                    let Some(entity) = slots[slot] else { return };
                    scene.detach(entity, SCRIPTS[script]);
                }
                Edit::Own(slot, owner) => {
                    let Some(entity) = slots[slot] else { return };
                    scene.own(entity, owner);
                }
                Edit::Join(slot, root) => {
                    let (Some(entity), Some(root)) = (slots[slot], slots[root]) else {
                        return;
                    };
                    scene.join(entity, root);
                }
                Edit::Leave(slot) => {
                    let Some(entity) = slots[slot] else { return };
                    scene.leave(entity);
                }
                Edit::Parent(child, parent) => {
                    let (Some(child), Some(parent)) = (slots[child], slots[parent]) else {
                        return;
                    };
                    // A node of an instance stays below its root, so that no two
                    // instances can hold each other.
                    if child != parent && scene.root_of(child).is_none_or(|root| root == child) {
                        scene.world.set_parent(child, parent);
                    }
                }
                Edit::Tick(tick) => self.tick(tick),
            }
        }

        fn tick(&mut self, tick: Tick) {
            if !tick.broken {
                self.repair();
            }
            let scene = &mut self.scene;
            if tick.lapsed {
                scene.world.swap_events();
                scene.world.swap_events();
            }
            if let Some(peer) = tick.blocked {
                scene.block(peer);
            }
            match scene.emit(tick.ready) {
                Ok(_) => assert!(scene.server.kept.is_some()),
                // An instance is sent whole. A client that has a part of one
                // gets the rest when it connects again.
                Err(EcsIrServerError::InvalidNodeHierarchy) => {
                    assert!(scene.server.kept.is_some());
                    scene.emit(&[]).unwrap();
                }
                Err(_) => assert!(tick.broken && scene.server.kept.is_none()),
            }
        }

        /// Takes away the scripts and instances that an emit refuses.
        fn repair(&mut self) {
            let scene = &mut self.scene;
            for entity in self.slots.into_iter().flatten() {
                if scene.has(entity, Script::Managed(ARMOR)) && !scene.has(entity, Script::Managed(HEALTH)) {
                    scene.detach(entity, Script::Managed(ARMOR));
                }
                if scene
                    .root_of(entity)
                    .is_some_and(|root| scene.root_of(root) != Some(root))
                {
                    scene.leave(entity);
                }
            }
        }
    }

    proptest! {
        #[test]
        fn the_kept_scripts_equal_the_world_after_every_tick(
            edits in proptest::collection::vec(edit(), 1..60),
        ) {
            let mut edited = Edited {
                scene: Scene::new(),
                slots: [None; SLOTS],
            };
            for edit in edits {
                edited.apply(edit);
            }

            edited.tick(Tick {
                ready: &BOTH,
                blocked: None,
                lapsed: false,
                broken: false,
            });
            let scene = &mut edited.scene;
            scene.emit(&BOTH).unwrap();
            prop_assert!(scene.covered);
            scene.assert_sent();
            prop_assert!(scene.emit(&BOTH).unwrap().is_empty());
            let work = scene.server.last_emit_work;
            prop_assert_eq!(
                (work.script_changes, work.managed_scripts_compared, work.column_holders_walked),
                (0, 0, 0)
            );
            prop_assert_eq!((work.membership_changes, work.fast_path_peers), (0, BOTH.len()));
        }
    }
}
