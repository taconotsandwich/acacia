use super::*;

const SCRIPT: ScriptTypeId = ScriptTypeId::from_raw_unchecked(41);
const MASK: CallbackMask = CallbackMask(CallbackMask::CB_UPDATE);

/// A world of `count` entities under one parent, each with an enabled,
/// lifecycle-active script whose handle is its place plus one, and the index
/// built and settled over them.
fn indexed_world(count: u64) -> (World, Entity, Vec<Entity>) {
    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    let mut map = ScriptTypeMap::new();
    register(&mut map, SCRIPT, MASK);
    world.insert_resource(map);
    world.insert_resource(ManagedScriptStore::new());
    let parent = world.spawn();
    let entities = (1..=count)
        .map(|handle| {
            let entity = world.spawn();
            world.set_parent(entity, parent);
            world
                .resource_mut::<ManagedScriptStore>()
                .insert(
                    entity,
                    SCRIPT,
                    ManagedScriptEntry::new(slot(entity, handle, MASK), Vec::new()),
                    0,
                )
                .unwrap();
            acacia_scripting_core::managed_component::attach(&mut world, entity, SCRIPT, true);
            set_lifecycle(&mut world, entity, true);
            entity
        })
        .collect();
    assert!(ensure_dispatch_index(&mut world));
    assert!(sent(&mut world).is_empty());
    (world, parent, entities)
}

fn set_lifecycle(world: &mut World, entity: Entity, active: bool) {
    world
        .resource_mut::<ManagedScriptStore>()
        .set_lifecycle_active(entity, SCRIPT, active)
        .unwrap();
}

fn write_bit(world: &mut World, entity: Entity, enabled: bool) {
    let component = acacia_scripting_core::managed_component::component_id(world, SCRIPT).unwrap();
    assert!(world.set_instance_enabled_by_id(entity, component, 0, enabled));
}

/// The enables and disables the index hands out now, by script handle, each
/// recorded in the store the way the transition system records it.
fn sent(world: &mut World) -> Vec<(u64, bool)> {
    assert!(ensure_dispatch_index(world));
    let mut transitions = Vec::new();
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    index.capture_activity_changes(world);
    index.collect_active_transitions(world, &mut transitions);
    world.insert_resource(index);
    let mut sent = transitions
        .into_iter()
        .map(|(attachment, gc_handle, _, _, _, active)| {
            set_lifecycle(world, attachment.key.entity, active);
            (gc_handle, active)
        })
        .collect::<Vec<_>>();
    sent.sort_unstable();
    sent
}

/// What a phase would dispatch after its refresh: the handles of the scripts
/// that are enabled on an entity active in the hierarchy.
fn dispatched(world: &mut World) -> Vec<u64> {
    assert!(ensure_dispatch_index(world));
    assert!(refresh_indexed_phase_activity(world));
    let mut handles = world
        .resource::<ScriptDispatchIndex>()
        .update_phase()
        .filter(|script| script.phase_active_in_hierarchy && script.enabled != 0)
        .map(|script| script.gc_handle)
        .collect::<Vec<_>>();
    handles.sort_unstable();
    handles
}

#[test]
fn a_bit_written_through_the_world_is_sent_once_each_way() {
    let (mut world, _, entities) = indexed_world(3);

    write_bit(&mut world, entities[1], false);
    assert_eq!(dispatched(&mut world), vec![1, 3]);
    assert_eq!(sent(&mut world), vec![(2, false)]);
    assert!(sent(&mut world).is_empty());

    write_bit(&mut world, entities[1], true);
    assert_eq!(dispatched(&mut world), vec![1, 2, 3]);
    assert_eq!(sent(&mut world), vec![(2, true)]);
    assert!(sent(&mut world).is_empty());
}

#[test]
fn a_bit_written_through_the_script_attachment_is_sent() {
    let (mut world, _, entities) = indexed_world(2);

    acacia_scripting_core::managed_component::set_enabled(&mut world, entities[0], SCRIPT, false).unwrap();

    assert_eq!(dispatched(&mut world), vec![2]);
    assert_eq!(sent(&mut world), vec![(1, false)]);
}

#[test]
fn an_attachment_repeated_with_the_other_enable_state_is_sent() {
    let (mut world, _, entities) = indexed_world(2);

    acacia_scripting_core::managed_component::attach(&mut world, entities[1], SCRIPT, false);

    assert_eq!(dispatched(&mut world), vec![1]);
    assert_eq!(sent(&mut world), vec![(2, false)]);
}

#[test]
fn a_change_between_two_phases_reaches_the_later_phase_and_is_still_sent() {
    let (mut world, _, entities) = indexed_world(2);
    assert_eq!(dispatched(&mut world), vec![1, 2]);

    write_bit(&mut world, entities[0], false);

    assert_eq!(dispatched(&mut world), vec![2]);
    assert_eq!(dispatched(&mut world), vec![2]);
    assert_eq!(sent(&mut world), vec![(1, false)]);
}

#[test]
fn two_changes_that_cancel_send_nothing_and_leave_the_script_dispatched() {
    let (mut world, _, entities) = indexed_world(2);

    write_bit(&mut world, entities[0], false);
    write_bit(&mut world, entities[0], true);

    assert!(sent(&mut world).is_empty());
    assert_eq!(dispatched(&mut world), vec![1, 2]);
    let index = world.resource::<ScriptDispatchIndex>();
    assert!(index.phase_activity_dirty.is_empty());
    assert!(index.transition_activity_dirty.is_empty());
}

#[test]
fn an_entity_destroyed_after_its_change_leaves_the_index_and_sends_nothing() {
    let (mut world, _, entities) = indexed_world(3);

    write_bit(&mut world, entities[0], false);
    world.despawn(entities[0]);

    assert!(sent(&mut world).is_empty());
    assert_eq!(world.resource::<ScriptDispatchIndex>().len(), 2);
    assert_eq!(dispatched(&mut world), vec![2, 3]);
}

#[test]
fn a_parent_turned_inactive_sends_the_disable_of_its_enabled_scripts_only() {
    let (mut world, parent, entities) = indexed_world(2);
    write_bit(&mut world, entities[1], false);
    assert_eq!(sent(&mut world), vec![(2, false)]);

    world.set_active(parent, false);
    assert!(dispatched(&mut world).is_empty());
    assert_eq!(sent(&mut world), vec![(1, false)]);

    world.set_active(parent, true);
    assert_eq!(dispatched(&mut world), vec![1]);
    assert_eq!(sent(&mut world), vec![(1, true)]);
}

#[test]
fn a_bit_written_under_an_inactive_parent_is_read_when_the_parent_turns_active() {
    let (mut world, parent, entities) = indexed_world(2);
    world.set_active(parent, false);
    assert_eq!(sent(&mut world), vec![(1, false), (2, false)]);

    write_bit(&mut world, entities[0], false);
    assert!(sent(&mut world).is_empty());
    assert!(dispatched(&mut world).is_empty());

    world.set_active(parent, true);
    assert_eq!(dispatched(&mut world), vec![2]);
    assert_eq!(sent(&mut world), vec![(2, true)]);
}

#[test]
fn an_index_built_after_the_change_sends_what_the_store_is_owed() {
    let (mut world, _, entities) = indexed_world(3);
    world.remove_resource::<ScriptDispatchIndex>();

    write_bit(&mut world, entities[2], false);

    assert_eq!(sent(&mut world), vec![(3, false)]);
    assert_eq!(dispatched(&mut world), vec![1, 2]);
    assert!(sent(&mut world).is_empty());
}

#[test]
fn a_script_type_registered_after_the_change_is_indexed_with_it() {
    let (mut world, _, entities) = indexed_world(2);
    let mut map = world.resource_mut::<ScriptTypeMap>();
    map.begin_registration_set();
    map.commit_registration_set();
    assert!(sent(&mut world).is_empty());
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());

    write_bit(&mut world, entities[0], false);
    assert!(sent(&mut world).is_empty());

    let mut map = world.resource_mut::<ScriptTypeMap>();
    map.begin_registration_set();
    register(&mut map, SCRIPT, MASK);
    map.commit_registration_set();

    assert_eq!(sent(&mut world), vec![(1, false)]);
    assert_eq!(dispatched(&mut world), vec![2]);
    assert_eq!(world.resource::<ScriptDispatchIndex>().rebuild_count(), 1);
}

#[test]
fn a_script_attached_to_the_index_out_of_step_with_its_store_entry_is_sent() {
    let (mut world, parent, _) = indexed_world(1);
    let entity = world.spawn();
    world.set_parent(entity, parent);
    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            SCRIPT,
            ManagedScriptEntry::new(slot(entity, 2, MASK), Vec::new()),
            0,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(&mut world, entity, SCRIPT, true);
    index_attached_script(&mut world, entity, SCRIPT, revisions_before);

    assert_eq!(sent(&mut world), vec![(2, true)]);
    assert!(sent(&mut world).is_empty());
}
