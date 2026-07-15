use super::fixtures::*;
use super::*;

#[test]
fn practical_mixed_script_workloads_dispatch_deterministically_at_product_scale() {
    const TYPE_COUNT: usize = 16;
    const COMBINATIONS: [&[usize]; 8] = [
        &[0],
        &[1, 2],
        &[3, 4, 5],
        &[6],
        &[7, 8],
        &[9, 10, 11],
        &[12, 13],
        &[14, 15, 0],
    ];

    fn callback_mask(type_index: usize) -> CallbackMask {
        let bits = match type_index % 8 {
            0 => CallbackMask::CB_START | CallbackMask::CB_UPDATE,
            1 => CallbackMask::CB_FIXED,
            2 => CallbackMask::CB_LATE,
            3 => CallbackMask::CB_UPDATE | CallbackMask::CB_FIXED,
            4 => CallbackMask::CB_UPDATE | CallbackMask::CB_LATE,
            5 => CallbackMask::CB_FIXED | CallbackMask::CB_LATE,
            6 => CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE,
            7 => {
                CallbackMask::CB_UPDATE
                    | CallbackMask::CB_FIXED
                    | CallbackMask::CB_LATE
                    | CallbackMask::CB_ON_ENABLE
                    | CallbackMask::CB_ON_DISABLE
            }
            _ => unreachable!(),
        };
        CallbackMask(bits)
    }

    for entity_count in [64usize, 256, 1_024] {
        clear_world_ptr();
        reset_counts();

        let mut world = setup_world_with_dispatcher();
        world.register_component::<acacia_ecs::Disabled>("Disabled");
        world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");

        let mut script_types = Vec::with_capacity(TYPE_COUNT);
        for type_index in 0..TYPE_COUNT {
            let script_type_id =
                ScriptTypeId(10_000 + u64::try_from(type_index).expect("mixed script type index"));
            register_script_type(
                &mut world,
                script_type_id,
                &format!("MixedScript{type_index}"),
                callback_mask(type_index),
            );
            script_types.push(script_type_id);
        }

        let mut next_handle = 1u64;
        let mut entity_scripts = Vec::with_capacity(entity_count);
        let mut baseline_slot_count = 0usize;
        for entity_index in 0..entity_count {
            let entity = world.spawn();
            let combination = COMBINATIONS[entity_index % COMBINATIONS.len()];
            let mut attached_types = Vec::with_capacity(combination.len());
            for &type_index in combination {
                let script_type_id = script_types[type_index];
                add_script(
                    &mut world,
                    entity,
                    script_type_id,
                    next_handle,
                    callback_mask(type_index),
                    true,
                    true,
                );
                next_handle += 1;
                attached_types.push(type_index);
                baseline_slot_count += 1;
            }
            entity_scripts.push((entity, attached_types));
        }

        script_active_transitions(&mut world);
        assert_eq!(
            world.resource::<ScriptDispatchIndex>().len(),
            baseline_slot_count
        );

        let mut inactive_entities = Vec::new();
        for (entity_index, (entity, _)) in entity_scripts.iter().enumerate() {
            if entity_index % 7 == 0 {
                world.set_active(*entity, false);
                inactive_entities.push(*entity);
            }
        }

        let expected_activity_transitions = entity_scripts
            .iter()
            .filter(|(entity, _)| !world.is_active_in_hierarchy(*entity))
            .map(|(_, types)| types.len())
            .sum::<usize>();
        script_active_transitions(&mut world);
        assert_eq!(
            disable_count(),
            u32::try_from(expected_activity_transitions).expect("mixed disable count")
        );

        let expected_phase_count = |mask_bit| {
            entity_scripts
                .iter()
                .filter(|(entity, _)| world.is_active_in_hierarchy(*entity))
                .flat_map(|(_, types)| types.iter().copied())
                .filter(|type_index| callback_mask(*type_index).has(mask_bit))
                .count()
        };
        let expected_update = expected_phase_count(CallbackMask::CB_UPDATE);
        let expected_fixed = expected_phase_count(CallbackMask::CB_FIXED);
        let expected_late = expected_phase_count(CallbackMask::CB_LATE);

        reset_counts();
        script_update(&mut world, 1.0 / 60.0);
        script_fixed_update(&mut world, 1.0 / 60.0);
        script_late_update(&mut world, 1.0 / 60.0);
        assert_eq!(
            update_count(),
            u32::try_from(expected_update).expect("mixed update count")
        );
        assert_eq!(
            fixed_count(),
            u32::try_from(expected_fixed).expect("mixed fixed count")
        );
        assert_eq!(
            late_count(),
            u32::try_from(expected_late).expect("mixed late count")
        );

        let wave_type_index = 15usize;
        let wave_type = script_types[wave_type_index];
        let wave_size = (entity_count / 2).min(64);
        let wave_entities = entity_scripts
            .iter()
            .map(|(entity, _)| *entity)
            .filter(|entity| world.is_active_in_hierarchy(*entity))
            .filter(|entity| {
                !world
                    .resource::<ManagedScriptStore>()
                    .contains(*entity, wave_type)
            })
            .take(wave_size)
            .collect::<Vec<_>>();
        assert_eq!(wave_entities.len(), wave_size);
        for entity in &wave_entities {
            attach_indexed_script(
                &mut world,
                *entity,
                wave_type,
                next_handle,
                callback_mask(wave_type_index),
            );
            next_handle += 1;
        }
        assert_eq!(
            world.resource::<ScriptDispatchIndex>().len(),
            baseline_slot_count + wave_size
        );

        reset_counts();
        script_update(&mut world, 1.0 / 60.0);
        script_fixed_update(&mut world, 1.0 / 60.0);
        script_late_update(&mut world, 1.0 / 60.0);
        assert_eq!(update_count() as usize, expected_update + wave_size);
        assert_eq!(fixed_count() as usize, expected_fixed + wave_size);
        assert_eq!(late_count() as usize, expected_late + wave_size);

        for entity in &wave_entities {
            let revisions_before = world.resource::<ManagedScriptStore>().revisions();
            assert!(world
                .resource_mut::<ManagedScriptStore>()
                .remove(*entity, wave_type)
                .is_some());
            remove_indexed_script(&mut world, *entity, wave_type, revisions_before);
        }
        assert_eq!(
            world.resource::<ScriptDispatchIndex>().len(),
            baseline_slot_count
        );

        reset_counts();
        script_update(&mut world, 1.0 / 60.0);
        script_fixed_update(&mut world, 1.0 / 60.0);
        script_late_update(&mut world, 1.0 / 60.0);
        assert_eq!(update_count() as usize, expected_update);
        assert_eq!(fixed_count() as usize, expected_fixed);
        assert_eq!(late_count() as usize, expected_late);

        reset_counts();
        for entity in &inactive_entities {
            world.set_active(*entity, true);
        }
        script_active_transitions(&mut world);
        assert_eq!(enable_count() as usize, expected_activity_transitions);
    }
}

#[test]
fn script_update_world_ptr_cleared_after_call() {
    clear_world_ptr();
    reset_counts();
    let mut world = setup_world_with_dispatcher();

    script_update(&mut world, 0.016);

    let result = acacia_scripting_core::ffi::world_ptr::with_world(|_| ());
    assert!(
        result.is_none(),
        "world ptr must be cleared after script_update returns"
    );
}

#[test]
fn script_update_skips_when_mask_missing_update_bit() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(100);
    let mask = CallbackMask(CallbackMask::CB_FIXED);
    register_script_type(&mut world, tid, "NoUpdate", mask);
    add_script(&mut world, entity, tid, 1000, mask, false, true);

    script_update(&mut world, 0.016);

    assert_eq!(
        start_count(),
        0,
        "Start must be skipped when CB_START not set"
    );
    assert_eq!(
        update_count(),
        0,
        "Update must be skipped when CB_UPDATE not set"
    );
    assert!(
        is_script_started(&mut world, entity, tid),
        "started flag must still be set even without CB_START",
    );
}

#[test]
fn script_fixed_update_skips_when_mask_missing_fixed_bit() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(101);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    register_script_type(&mut world, tid, "NoFixed", mask);
    add_script(&mut world, entity, tid, 1010, mask, true, true);

    script_fixed_update(&mut world, 0.02);

    assert_eq!(
        fixed_count(),
        0,
        "FixedUpdate must be skipped when CB_FIXED not set"
    );
}

#[test]
fn script_late_update_skips_when_mask_missing_late_bit() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(102);
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    register_script_type(&mut world, tid, "NoLate", mask);
    add_script(&mut world, entity, tid, 1020, mask, true, true);

    script_late_update(&mut world, 0.016);

    assert_eq!(
        late_count(),
        0,
        "LateUpdate must be skipped when CB_LATE not set"
    );
}
