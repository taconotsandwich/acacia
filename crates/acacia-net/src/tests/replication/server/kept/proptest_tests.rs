use proptest::prelude::*;

use super::*;

const SLOTS: usize = 6;

#[derive(Clone, Copy, Debug)]
enum Edit {
    /// Despawns the entity of the slot, and spawns another one if set.
    Replace(usize, bool),
    /// Attaches a script with a value, and what it requires. One that is
    /// there is removed first.
    Attach(usize, usize, u32),
    Detach(usize, usize),
    Own(usize, Option<ConnectionId>),
    /// Makes the first slot a node of the instance of the second, and moves it
    /// below that root if the hierarchy can take it.
    Join(usize, usize),
    /// Replaces the entity of the first slot with a copy of the second.
    Copy(usize, usize),
    Leave(usize),
    /// Moves the first slot below the second, or out of its parent if it is the
    /// same. A node is in a later slot than its parent, so no cycle is made.
    Parent(usize, usize),
    /// Gives the entity a role of its own, or takes it away.
    Limit(usize, Option<&'static str>),
    Tick(Tick),
}

#[derive(Clone, Copy, Debug)]
struct Tick {
    ready: &'static [ConnectionId],
    blocked: Option<ConnectionId>,
    /// Whether the world drops its record of the despawned entities first.
    lapsed: bool,
    /// Whether the server lost count of what the scripts wrote.
    resynced: bool,
    /// Whether the edits can leave scripts or instances that are refused.
    broken: bool,
}

fn edit() -> impl Strategy<Value = Edit> {
    let slot = || 0..SLOTS;
    let pair = || (slot(), slot()).prop_map(|(a, b)| (a.max(b), a.min(b)));
    let peer = || prop_oneof![Just(None), Just(Some(FIRST)), Just(Some(SECOND))];
    let role = prop::sample::select(vec![None, Some("any"), Some("client"), Some("server")]);
    let ready = prop_oneof![
        1 => Just(&[][..]),
        1 => Just(&BOTH[..1]),
        3 => Just(&BOTH[..]),
    ];
    let tick = (
        ready,
        peer(),
        any::<bool>(),
        prop::bool::weighted(0.1),
        prop::bool::weighted(0.15),
    );
    prop_oneof![
        2 => (slot(), prop::bool::weighted(0.8)).prop_map(|(slot, spawn)| Edit::Replace(slot, spawn)),
        4 => (slot(), 0..SCRIPTS.len(), 0..4u32)
            .prop_map(|(slot, script, value)| Edit::Attach(slot, script, value)),
        3 => (slot(), 0..SCRIPTS.len()).prop_map(|(slot, script)| Edit::Detach(slot, script)),
        2 => (slot(), peer()).prop_map(|(slot, owner)| Edit::Own(slot, owner)),
        3 => (slot(), slot()).prop_map(|(slot, root)| Edit::Join(slot, root)),
        1 => pair().prop_map(|(slot, source)| Edit::Copy(slot, source)),
        1 => slot().prop_map(Edit::Leave),
        3 => pair().prop_map(|(child, parent)| Edit::Parent(child, parent)),
        2 => (slot(), role).prop_map(|(slot, role)| Edit::Limit(slot, role)),
        6 => tick.prop_map(|(ready, blocked, lapsed, resynced, broken)| {
            Edit::Tick(Tick { ready, blocked, lapsed, resynced, broken })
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
            Edit::Attach(slot, script, value) => {
                let Some(entity) = slots[slot] else { return };
                if matches!(SCRIPTS[script], Script::Managed(ARMOR)) && !scene.has(entity, SCRIPTS[0]) {
                    scene.attach(entity, SCRIPTS[0]);
                }
                scene.reattach(entity, SCRIPTS[script], value);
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
                let (Some(entity), Some(instance)) = (slots[slot], slots[root]) else {
                    return;
                };
                if slot > root {
                    scene.join(entity, instance);
                } else {
                    scene.join_in_place(entity, instance);
                }
            }
            Edit::Copy(slot, source) => {
                let (false, Some(node)) = (slot == source, slots[source]) else {
                    return;
                };
                if let Some(entity) = slots[slot].take() {
                    scene.despawn(entity);
                }
                slots[slot] = Some(scene.copy(node));
            }
            Edit::Leave(slot) => {
                let Some(entity) = slots[slot] else { return };
                scene.leave(entity);
            }
            Edit::Parent(child, parent) => {
                let (Some(child), Some(parent)) = (slots[child], slots[parent]) else {
                    return;
                };
                if child == parent {
                    scene.world.remove_parent(child);
                } else {
                    scene.world.set_parent(child, parent);
                }
            }
            Edit::Limit(slot, role) => {
                let Some(entity) = slots[slot] else { return };
                scene.limit(entity, role);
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
        match scene.emit_after(tick.ready, tick.resynced) {
            Ok(_) => assert!(scene.server.kept.is_some()),
            Err(_) => assert!(tick.broken && scene.server.kept.is_none()),
        }
    }

    /// Takes away the scripts and instances that an emit refuses.
    fn repair(&mut self) {
        let scene = &mut self.scene;
        // A copy brings the nodes below it, which have no slot.
        for entity in scene.world.entities().collect::<Vec<_>>() {
            if scene.has(entity, Script::Managed(ARMOR)) && !scene.has(entity, Script::Managed(HEALTH)) {
                scene.detach(entity, Script::Managed(ARMOR));
            }
            if scene
                .root_of(entity)
                .is_some_and(|root| scene.world.is_alive(root) && scene.root_of(root) != Some(root))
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
            resynced: false,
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
