use super::support::*;
use acacia_scripting_core::script_packet::wire::OwnerKey;
use acacia_scripting_core::{ScriptFieldMutation, ScriptMutationJournal};

const LAYOUT_ID: u64 = 0x51;
const SPEED_FIELD_ID: u64 = 1;

fn generation_now() -> u64 {
    let mut address = 0u64;
    // SAFETY: `address` is a writable local `u64`.
    let status = unsafe { acacia_script_fixed_blob_generation_address(&mut address) };
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: the export hands out the address of a process-wide `u64` that lives
    // for the whole process and is only advanced atomically.
    unsafe { std::ptr::read_volatile(address as *const u64) }
}

struct BlobView {
    status: StatusCode,
    address: u64,
    len: u32,
    generation: u64,
}

fn lookup(entity: FfiEntity, attachment_identity: u64) -> BlobView {
    let mut view = BlobView {
        status: StatusCode::Ok,
        address: 0,
        len: 0,
        generation: 0,
    };
    // SAFETY: every output points at a writable field of the local `view`.
    view.status = unsafe {
        acacia_script_fixed_blob_lookup(
            entity,
            TYPE_ID,
            attachment_identity,
            &mut view.address,
            &mut view.len,
            &mut view.generation,
        )
    };
    view
}

fn publish(records: &[[u64; FIXED_FIELD_PUBLISH_RECORD_WORDS]]) -> StatusCode {
    // SAFETY: `records` is a live slice of whole records for this call.
    unsafe { acacia_script_fixed_fields_publish(records.as_ptr().cast(), records.len() as u32) }
}

fn drain_journal(world: &mut World) -> Vec<ScriptFieldMutation> {
    world
        .get_resource_mut::<ScriptMutationJournal>()
        .map(|journal| journal.drain().fields)
        .unwrap_or_default()
}

#[test]
fn lookup_hands_out_the_blob_a_script_owns() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));

        let view = lookup(entity, identity);

        assert_eq!(view.status, StatusCode::Ok);
        assert_eq!(view.len, 4);
        assert!(view.generation <= generation_now());
        // SAFETY: the lookup just returned a live four-byte blob, and nothing frees
        // it before this write.
        unsafe { std::ptr::write_unaligned(view.address as *mut f32, 9.25) };
        scope.with_mut(|world| {
            assert_eq!(
                script_fixed_fields(world, acacia_core::Entity::from(entity), TYPE_ID),
                9.25f32.to_le_bytes(),
                "a write at the handed-out address is the stored field value"
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn lookup_rejects_a_replaced_attachment_and_a_missing_script() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));

        assert_eq!(
            lookup(entity, identity + 1).status,
            StatusCode::InvalidHandle
        );
        assert_eq!(lookup(entity, 0).status, StatusCode::InvalidArgument);
        let bare = acacia_entity_create();
        assert_eq!(lookup(bare, identity).status, StatusCode::ScriptNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn detaching_a_script_moves_the_generation() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        let before = lookup(entity, identity).generation;

        assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);

        assert!(
            generation_now() > before,
            "freeing the blob tells managed code its address is stale"
        );
        assert_eq!(lookup(entity, identity).status, StatusCode::ScriptNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn publish_records_live_owners_and_skips_replaced_ones() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        scope.with_mut(drain_journal);

        let live = [entity.0, TYPE_ID.0, LAYOUT_ID, identity, SPEED_FIELD_ID];
        let replaced = [entity.0, TYPE_ID.0, LAYOUT_ID, identity + 1, SPEED_FIELD_ID];
        assert_eq!(publish(&[live, replaced]), StatusCode::Ok);

        let owner =
            OwnerKey::script(entity.0, TYPE_ID.0, LAYOUT_ID, identity).expect("valid script owner");
        assert_eq!(
            scope.with_mut(drain_journal),
            vec![ScriptFieldMutation {
                owner,
                field_id: SPEED_FIELD_ID as u32,
            }]
        );
    })
    .expect("no world is bound");
}

#[test]
fn publish_rejects_a_malformed_record_before_recording_anything() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        scope.with_mut(drain_journal);

        let live = [entity.0, TYPE_ID.0, LAYOUT_ID, identity, SPEED_FIELD_ID];
        let zero_field = [entity.0, TYPE_ID.0, LAYOUT_ID, identity, 0];
        let wide_field = [
            entity.0,
            TYPE_ID.0,
            LAYOUT_ID,
            identity,
            u64::from(u32::MAX) + 1,
        ];

        assert_eq!(publish(&[live, zero_field]), StatusCode::InvalidArgument);
        assert_eq!(publish(&[live, wide_field]), StatusCode::InvalidArgument);
        // SAFETY: a null pointer is rejected before it is read.
        let null_status = unsafe { acacia_script_fixed_fields_publish(std::ptr::null(), 1) };
        assert_eq!(null_status, StatusCode::InvalidArgument);
        assert!(scope.with_mut(drain_journal).is_empty());
    })
    .expect("no world is bound");
}
