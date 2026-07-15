use super::fixtures::*;
use super::*;

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------
// Authoritative fixed-blob storage remains native during dispatch.
// ---------------------------------------------------------------------------

fn register_field_blob(
    world: &mut World,
    script_type_id: ScriptTypeId,
    user_field_size: usize,
) -> usize {
    fn align_up(value: usize, align: usize) -> usize {
        debug_assert!(align.is_power_of_two());
        (value + align - 1) & !(align - 1)
    }

    let align = if user_field_size >= 8 {
        8
    } else if user_field_size >= 4 {
        4
    } else {
        1
    };
    let blob_size = align_up(user_field_size, align);
    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        script_type_id,
        blob_size,
        align,
        user_field_size,
    );
    blob_size
}

#[test]
fn fixed_blob_storage_is_not_part_of_batch_dispatch() {
    clear_world_ptr();
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let tid = ScriptTypeId(300);
    register_script_type(&mut world, tid, "NativeBlob", CallbackMask::ALL);
    let blob_size = register_field_blob(&mut world, tid, 8);
    let entity = world.spawn();
    add_script(&mut world, entity, tid, 3000, CallbackMask::ALL, true, true);

    world
        .resource_mut::<ManagedScriptStore>()
        .fixed_fields_mut(entity, tid)
        .unwrap()
        .fill(0xA5);

    script_update(&mut world, 0.016);

    assert_eq!(update_count(), 1);
    assert_eq!(batch_calls(), vec![(PHASE_UPDATE, 1)]);
    let bytes = world
        .resource::<ManagedScriptStore>()
        .get(entity, tid)
        .unwrap()
        .fixed_fields();
    assert_eq!(bytes.len(), blob_size);
    assert!(bytes.iter().all(|byte| *byte == 0xA5));
}
