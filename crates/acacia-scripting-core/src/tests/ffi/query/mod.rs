use super::*;
use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_ecs::world::World;

#[test]
fn begin_and_end_query_no_crash() {
    let mut world = World::new();
    set_world_ptr(&mut world as *mut World);

    let type_ids: [FfiComponentTypeId; 0] = [];
    let mut handle: u32 = u32::MAX;
    let status = unsafe { acacia_query_begin(type_ids.as_ptr(), 0, &mut handle as *mut u32) };
    assert_eq!(status, StatusCode::Ok);
    acacia_query_end(handle);

    clear_world_ptr();
}

#[test]
fn empty_query_returns_false_immediately() {
    let mut world = World::new();
    set_world_ptr(&mut world as *mut World);

    // Create a query for an unregistered component -- no tables will match.
    let type_ids = [FfiComponentTypeId(0xDEAD_BEEF)];
    let mut handle: u32 = u32::MAX;
    let status = unsafe { acacia_query_begin(type_ids.as_ptr(), 1, &mut handle as *mut u32) };
    assert_eq!(status, StatusCode::Ok);

    let mut ptrs: [*const u8; 1] = [std::ptr::null()];
    let mut sizes: [u32; 1] = [0];
    let mut count: u32 = 0;
    let has_next = unsafe {
        acacia_query_next_archetype(
            handle,
            ptrs.as_mut_ptr(),
            sizes.as_mut_ptr(),
            &mut count as *mut u32,
        )
    };
    assert_eq!(has_next, FfiBool::FALSE);

    acacia_query_end(handle);
    clear_world_ptr();
}

#[test]
fn query_returns_typed_column_raw_parts() {
    #[derive(acacia_ecs::Component)]
    #[repr(C)]
    struct TestPosition {
        x: u32,
    }

    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, TestPosition { x: 17 });
    set_world_ptr(&mut world as *mut World);

    let type_ids = [FfiComponentTypeId(ComponentTypeId::of::<TestPosition>().0)];
    let mut handle = u32::MAX;
    let status = unsafe { acacia_query_begin(type_ids.as_ptr(), 1, &mut handle) };
    assert_eq!(status, StatusCode::Ok);

    let mut ptrs = [std::ptr::null(); 1];
    let mut sizes = [0; 1];
    let mut count = 0;
    let has_next = unsafe {
        acacia_query_next_archetype(handle, ptrs.as_mut_ptr(), sizes.as_mut_ptr(), &mut count)
    };
    assert_eq!(has_next, FfiBool::TRUE);
    assert_eq!(count, 1);
    assert_eq!(sizes[0] as usize, std::mem::size_of::<TestPosition>());
    assert_eq!(unsafe { (*ptrs[0].cast::<TestPosition>()).x }, 17);

    acacia_query_end(handle);
    clear_world_ptr();
}
