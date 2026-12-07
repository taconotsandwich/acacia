use std::sync::atomic::{AtomicU32, Ordering};

use acacia_script_fields::fixed_field_arena::{FIXED_ARENA_SLOT_HEADER_BYTES, FIXED_ARENA_WORD_BYTES};
use acacia_scripting_core::script_packet::wire::OwnerKey;
use acacia_scripting_core::{ScriptFieldMutation, ScriptMutationJournal};

use super::support::*;

const LAYOUT_ID: u64 = 0x51;
const SPEED_FIELD_ID: u64 = 1;

struct SlotView {
    status: StatusCode,
    page: u16,
    word_offset: u16,
    len: u32,
    generation: u32,
}

fn page_address(page: u16) -> Result<*mut u8, StatusCode> {
    let mut raw = 0u64;
    // SAFETY: `raw` is a writable local `u64`.
    let status = unsafe { acacia_script_fixed_arena_page_address(page, &mut raw) };
    if status != StatusCode::Ok {
        return Err(status);
    }
    Ok(std::ptr::with_exposed_provenance_mut(raw as usize))
}

fn read_slot_generation(page: u16, word_offset: u16) -> u32 {
    let base = page_address(page).expect("arena page base must be resolvable");
    // SAFETY: `word_offset` addresses the 8-byte aligned atomic header of a live or retired slot
    // within the permanently mapped 128 KiB page `base`.
    let header = unsafe {
        &*base
            .add(usize::from(word_offset) * FIXED_ARENA_WORD_BYTES)
            .cast::<AtomicU32>()
    };
    header.load(Ordering::Acquire)
}

fn lookup(entity: FfiEntity, attachment_identity: u64) -> SlotView {
    let mut view = SlotView {
        status: StatusCode::Ok,
        page: 0,
        word_offset: 0,
        len: 0,
        generation: 0,
    };
    // SAFETY: every output points at a writable field of the local `view`.
    view.status = unsafe {
        acacia_script_fixed_arena_slot_lookup(
            entity,
            TYPE_ID,
            attachment_identity,
            &mut view.page,
            &mut view.word_offset,
            &mut view.len,
            &mut view.generation,
        )
    };
    view
}

fn publish(records: &[[u64; FIXED_FIELD_PUBLISH_RECORD_WORDS]]) -> StatusCode {
    let word_count = (records.len() * FIXED_FIELD_PUBLISH_RECORD_WORDS) as u32;
    // SAFETY: `records` contains `word_count` contiguous initialized `u64` words.
    unsafe { acacia_script_fixed_fields_publish(records.as_ptr().cast(), word_count) }
}

fn drain_journal(world: &mut World) -> Vec<ScriptFieldMutation> {
    world
        .get_resource_mut::<ScriptMutationJournal>()
        .map(|journal| journal.drain().fields)
        .unwrap_or_default()
}

#[test]
fn lookup_hands_out_arena_slot_a_script_owns() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));

        let view = lookup(entity, identity);

        assert_eq!(view.status, StatusCode::Ok);
        assert_eq!(view.len, 4);
        assert_ne!(view.generation, 0);
        assert_eq!(read_slot_generation(view.page, view.word_offset), view.generation);
        let base = page_address(view.page).expect("allocated page resolves");
        // SAFETY: the lookup just returned a live 4-byte payload at `slot + 8`, and nothing
        // frees or borrows it concurrently before this write.
        unsafe {
            let payload =
                base.add(usize::from(view.word_offset) * FIXED_ARENA_WORD_BYTES + FIXED_ARENA_SLOT_HEADER_BYTES);
            std::ptr::write_unaligned(payload.cast::<f32>(), 9.25);
        }
        scope.with_mut(|world| {
            assert_eq!(
                script_fixed_fields(world, acacia_core::Entity::from(entity), TYPE_ID),
                9.25f32.to_le_bytes(),
                "a write at the arena slot payload is the stored field value"
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn lookup_and_page_address_reject_invalid_inputs() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));

        assert_eq!(lookup(entity, identity + 1).status, StatusCode::InvalidHandle);
        assert_eq!(lookup(entity, 0).status, StatusCode::InvalidArgument);
        let bare = acacia_entity_create();
        assert_eq!(lookup(bare, identity).status, StatusCode::ScriptNotFound);
        assert_eq!(page_address(u16::MAX), Err(StatusCode::InvalidArgument));
        // SAFETY: null output pointer is rejected before dereferencing.
        let null_page_status = unsafe { acacia_script_fixed_arena_page_address(0, std::ptr::null_mut()) };
        assert_eq!(null_page_status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn detaching_one_script_zeroes_only_its_slot_header() {
    let mut world = setup_world_with_lifecycle();
    // Use a distinct 256-byte slot class so concurrent `speed_field_map()` tests cannot pop this
    // freed slot from the process-global arena freelist before its zeroed header is observed.
    world.insert_resource(empty_blob_field_map(256, 8));
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let detached = acacia_entity_create();
        let sibling = acacia_entity_create();
        assert_eq!(acacia_script_attach(detached, TYPE_ID, GC_HANDLE), StatusCode::Ok);
        assert_eq!(
            acacia_script_attach(sibling, TYPE_ID, FfiGCHandle(GC_HANDLE.0 + 1)),
            StatusCode::Ok
        );
        let detached_identity = scope.with_mut(|world| script_attachment_identity(world, detached, TYPE_ID));
        let sibling_identity = scope.with_mut(|world| script_attachment_identity(world, sibling, TYPE_ID));
        let detached_view = lookup(detached, detached_identity);
        let sibling_view = lookup(sibling, sibling_identity);

        assert_eq!(acacia_script_detach(detached, TYPE_ID), StatusCode::Ok);

        assert_eq!(read_slot_generation(detached_view.page, detached_view.word_offset), 0);
        assert_eq!(
            read_slot_generation(sibling_view.page, sibling_view.word_offset),
            sibling_view.generation
        );
        assert_eq!(lookup(detached, detached_identity).status, StatusCode::ScriptNotFound);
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

        let owner = OwnerKey::script(entity.0, TYPE_ID.0, LAYOUT_ID, identity).expect("valid script owner");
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
fn publish_rejects_malformed_word_counts_and_records_before_recording() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
        let entity = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        scope.with_mut(drain_journal);

        let live = [entity.0, TYPE_ID.0, LAYOUT_ID, identity, SPEED_FIELD_ID];
        let zero_field = [entity.0, TYPE_ID.0, LAYOUT_ID, identity, 0];
        let wide_field = [entity.0, TYPE_ID.0, LAYOUT_ID, identity, u64::from(u32::MAX) + 1];

        assert_eq!(publish(&[live, zero_field]), StatusCode::InvalidArgument);
        assert_eq!(publish(&[live, wide_field]), StatusCode::InvalidArgument);
        // SAFETY: partial record word count is rejected before reading `live`.
        let partial_status = unsafe { acacia_script_fixed_fields_publish(live.as_ptr(), 4) };
        assert_eq!(partial_status, StatusCode::InvalidArgument);
        // SAFETY: null pointer is rejected before dereferencing.
        let null_status = unsafe { acacia_script_fixed_fields_publish(std::ptr::null(), 5) };
        assert_eq!(null_status, StatusCode::InvalidArgument);
        assert!(scope.with_mut(drain_journal).is_empty());
    })
    .expect("no world is bound");
}
