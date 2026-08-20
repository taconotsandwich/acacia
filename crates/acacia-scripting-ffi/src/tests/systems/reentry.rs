use super::fixtures::*;
use super::*;

thread_local! {
    static WORLD_MUT_COUNT: Cell<u32> = const { Cell::new(0) };
    static UPDATE_ACTIVE_COMMAND: Cell<Option<(u64, bool)>> = const { Cell::new(None) };
}

fn hook_update_with_world_mut(_gc: u64, _entity: u64, _dt: f32) {
    let result = world_ptr::with_world_mut(|world| {
        let _ = world.alive_count();
    });
    if result.is_some() {
        WORLD_MUT_COUNT.with(|c| c.set(c.get() + 1));
    }
}

fn hook_update_sets_target_active(_gc: u64, _entity: u64, _dt: f32) {
    let Some((bits, active)) = UPDATE_ACTIVE_COMMAND.with(Cell::get) else {
        return;
    };
    script_commands::push_command(script_commands::CoreCommand::SetActive {
        entity: Entity::new(bits as u32, (bits >> 32) as u32),
        active,
    });
}

fn phase_activity_world(target_initially_active: bool) -> (World, Entity) {
    reset_counts();
    let mut world = setup_world_with_dispatcher();
    world.register_component::<acacia_ecs::Disabled>("Disabled");
    world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");
    let update_type = ScriptTypeId(575);
    let late_type = ScriptTypeId(576);
    register_script_type(
        &mut world,
        update_type,
        "ActivityController",
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    register_script_type(
        &mut world,
        late_type,
        "ActivityTarget",
        CallbackMask(
            CallbackMask::CB_LATE | CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE,
        ),
    );
    let controller = world.spawn();
    let target = world.spawn();
    world.set_active(target, target_initially_active);
    add_script(
        &mut world,
        controller,
        update_type,
        5750,
        CallbackMask(CallbackMask::CB_UPDATE),
        true,
        true,
    );
    add_script(
        &mut world,
        target,
        late_type,
        5760,
        CallbackMask(
            CallbackMask::CB_LATE | CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE,
        ),
        true,
        true,
    );
    HOOK_UPDATE.with(|hook| hook.set(Some(hook_update_sets_target_active)));
    (world, target)
}

#[test]
fn update_command_deactivation_skips_late_update_and_preserves_disable_transition() {
    let (mut world, target) = phase_activity_world(true);
    UPDATE_ACTIVE_COMMAND.with(|command| command.set(Some((entity_bits(target), false))));

    script_update(&mut world, 0.016);
    assert!(!world.is_active_in_hierarchy(target));
    script_late_update(&mut world, 0.016);
    assert_eq!(late_count(), 0);
    script_active_transitions(&mut world);
    assert_eq!(disable_count(), 1);
    UPDATE_ACTIVE_COMMAND.with(|command| command.set(None));
}

#[test]
fn update_command_activation_enables_late_update_and_preserves_enable_transition() {
    let (mut world, target) = phase_activity_world(false);
    UPDATE_ACTIVE_COMMAND.with(|command| command.set(Some((entity_bits(target), true))));

    script_update(&mut world, 0.016);
    assert!(world.is_active_in_hierarchy(target));
    script_late_update(&mut world, 0.016);
    assert_eq!(late_count(), 1);
    script_active_transitions(&mut world);
    assert_eq!(enable_count(), 1);
    UPDATE_ACTIVE_COMMAND.with(|command| command.set(None));
}

#[test]
fn managed_script_removal_prunes_live_entity_from_dispatch_index() {
    reset_counts();
    let mut world = setup_world_with_dispatcher();
    let script_type = ScriptTypeId(577);
    register_script_type(
        &mut world,
        script_type,
        "RawRemoval",
        CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_LATE),
    );
    let entity = world.spawn();
    add_script(
        &mut world,
        entity,
        script_type,
        5770,
        CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_LATE),
        true,
        true,
    );
    script_update(&mut world, 0.016);
    assert_eq!(update_count(), 1);
    assert_eq!(world.resource::<ScriptDispatchIndex>().len(), 1);

    let revisions_before = world.resource::<ManagedScriptStore>().revisions();
    assert!(world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type)
        .is_some());
    remove_indexed_script(&mut world, entity, script_type, revisions_before);
    reset_counts();
    script_late_update(&mut world, 0.016);

    assert_eq!(late_count(), 0);
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());
}

#[test]
fn batched_callbacks_can_borrow_world_mut_through_ffi() {
    clear_world_ptr();
    reset_counts();
    WORLD_MUT_COUNT.with(|c| c.set(0));

    let mut world = setup_world_with_dispatcher();
    HOOK_UPDATE.with(|h| h.set(Some(hook_update_with_world_mut)));

    for i in 0..8u64 {
        let tid = ScriptTypeId(580 + i);
        let name = format!("WorldMut{i}");
        register_script_type(&mut world, tid, &name, CallbackMask::ALL);
        let entity = world.spawn();
        add_script(
            &mut world,
            entity,
            tid,
            5800 + i * 10,
            CallbackMask::ALL,
            true,
            true,
        );
    }

    script_update(&mut world, 0.016);

    assert_eq!(
        WORLD_MUT_COUNT.with(|c| c.get()),
        8,
        "every batched callback must be able to borrow World mutably via the FFI"
    );
}

#[test]
fn fixed_and_late_reuse_dispatch_scratch() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    for i in 0..8u64 {
        let tid = ScriptTypeId(590 + i);
        let name = format!("Scratch{i}");
        register_script_type(&mut world, tid, &name, CallbackMask::ALL);
        let entity = world.spawn();
        add_script(
            &mut world,
            entity,
            tid,
            5900 + i * 10,
            CallbackMask::ALL,
            true,
            true,
        );
    }

    script_fixed_update(&mut world, 0.02);
    let capacity = world
        .resource::<ScriptDispatchScratch>()
        .phase_entries
        .capacity();
    assert!(capacity >= 8);
    assert_eq!(fixed_count(), 8);

    script_fixed_update(&mut world, 0.02);
    assert_eq!(
        world
            .resource::<ScriptDispatchScratch>()
            .phase_entries
            .capacity(),
        capacity
    );
    assert_eq!(fixed_count(), 16);

    script_late_update(&mut world, 0.016);
    assert_eq!(
        world
            .resource::<ScriptDispatchScratch>()
            .phase_entries
            .capacity(),
        capacity
    );
    assert_eq!(late_count(), 8);
}

#[test]
fn sequential_dispatch_is_split_from_systems_root() {
    let systems_src = include_str!("../../systems.rs");
    let sequential_src = include_str!("../../systems/sequential.rs");

    assert!(
        systems_src.contains("mod sequential;"),
        "systems root must register a focused sequential module"
    );
    assert!(
        systems_src.contains("pub use sequential::{"),
        "systems root must re-export sequential lifecycle entry points"
    );
    for token in [
        "pub fn script_update(",
        "pub fn script_active_transitions(",
        "pub fn script_fixed_update(",
        "pub fn script_late_update(",
        "pub fn script_swap_events(",
        "fn flush_script_commands(",
    ] {
        assert!(
            sequential_src.contains(token),
            "sequential module must own `{token}`"
        );
        assert!(
            !systems_src.contains(token),
            "systems root must not own `{token}`"
        );
    }
}
