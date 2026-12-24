//! The packages' detach hooks when the server ends a script, or the entity that
//! has it: once for each attachment, after its `OnDestroy`.

use acacia_scripting_core::script_teardown::{register_detach_hook, run_entity_detach_hooks};

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Detached {
    entity: Entity,
    script_type_id: u64,
    attachment_identity: u64,
    /// How many dispatches the managed host had before the hook.
    dispatches: usize,
}

thread_local! {
    static DETACHED: RefCell<Vec<Detached>> = const { RefCell::new(Vec::new()) };
}

/// A client whose one replica has both scripts live, and the replica.
fn replica_with_both_scripts() -> (ReferenceFixture, Entity) {
    struct Package;
    register_detach_hook::<Package>(|world, entity, script_type, attachment_identity| {
        assert!(has_managed_script(world, entity, script_type.value()));
        DETACHED.with_borrow_mut(|detached| {
            detached.push(Detached {
                entity,
                script_type_id: script_type.value(),
                attachment_identity,
                dispatches: TEARDOWN_DISPATCHES.get(),
            });
        });
    });
    let mut fixture = ReferenceFixture::new();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture.install_managed_lifecycle();
    fixture.install_managed_handle(entity, REFERENCE_SCRIPT_B);
    DETACHED.take();
    (fixture, entity)
}

/// What the hook sees when `script_type_id` ends: the one dispatch before it has
/// the script's callbacks.
fn detached(world: &World, entity: Entity, script_type_id: u64) -> Detached {
    let store = world.resource::<ManagedScriptStore>();
    let entry = store
        .get(entity, ScriptTypeId::from_raw_unchecked(script_type_id))
        .unwrap();
    Detached {
        entity,
        script_type_id,
        attachment_identity: entry.attachment_identity(),
        dispatches: 1,
    }
}

fn apply(fixture: &mut ReferenceFixture, sequence: u64, despawns: Vec<NetworkEntityId>, removals: &[u64]) {
    let removals = removals
        .iter()
        .map(|script_type_id| NetworkScriptKey::new(fixture.network_id, *script_type_id).unwrap())
        .collect();
    let batch = SnapshotBatch::new(
        NonZeroU64::new(sequence).unwrap(),
        Default::default(),
        Vec::new(),
        despawns,
        removals,
        Vec::new(),
    )
    .unwrap();
    TEARDOWN_DISPATCHES.set(0);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch)
        .unwrap();
}

#[test]
fn a_script_the_server_removes_runs_the_hook_and_the_other_runs_it_with_its_entity() {
    let (mut fixture, entity) = replica_with_both_scripts();
    let removed = detached(&fixture.world, entity, REFERENCE_SCRIPT_B);
    let kept = detached(&fixture.world, entity, REFERENCE_SCRIPT_A);

    apply(&mut fixture, 2, Vec::new(), &[REFERENCE_SCRIPT_B]);

    assert_eq!(DETACHED.take(), [removed]);
    assert!(!has_managed_script(&fixture.world, entity, REFERENCE_SCRIPT_B));
    assert_eq!(detached(&fixture.world, entity, REFERENCE_SCRIPT_A), kept);

    let network_id = fixture.network_id;
    apply(&mut fixture, 3, vec![network_id], &[]);

    assert!(!fixture.world.is_alive(entity));
    assert_eq!(DETACHED.take(), [kept]);
}

#[test]
fn a_replica_whose_world_observes_script_teardown_runs_each_hook_once() {
    let (mut fixture, entity) = replica_with_both_scripts();
    fixture.world.register_despawn_observer(|world, entity| {
        fire_entity_script_teardown(world, entity);
        run_entity_detach_hooks(world, entity);
        world.resource_mut::<ManagedScriptStore>().remove_entity(entity);
        fire_entity_reference_teardown(world, entity).unwrap();
    });
    fixture.world.insert_resource(ScriptTeardownObserverInstalled);
    let expected = [REFERENCE_SCRIPT_A, REFERENCE_SCRIPT_B].map(|script| detached(&fixture.world, entity, script));

    assert_eq!(fixture.client.reset(&mut fixture.world).unwrap(), 1);

    assert!(!fixture.world.is_alive(entity));
    assert_eq!(DETACHED.take(), expected);
}
