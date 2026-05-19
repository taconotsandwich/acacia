use crate::ffi::world_ptr::with_world;
use crate::types::FfiEntity;

fn entity_to_ffi(e: acacia_core::Entity) -> FfiEntity {
    FfiEntity((e.generation() as u64) << 32 | e.index() as u64)
}

/// Find the first entity whose `Name` component matches `name_ptr`/`name_len`.
///
/// Returns `FfiEntity(0)` if no match is found, the name is invalid, or no
/// World is set. This performs a linear scan over all live entities.
///
/// # Safety
///
/// `name_ptr` must point to `name_len` bytes of valid UTF-8, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_find_entity_by_name(
    name_ptr: *const u8,
    name_len: i32,
) -> FfiEntity {
    if name_ptr.is_null() || name_len < 0 {
        return FfiEntity(0);
    }
    let name = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(name_ptr, name_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => return FfiEntity(0),
    };

    with_world(|world| {
        for entity in world.all_entities() {
            if let Some(n) = world.get_component::<acacia_ecs::tags::Name>(entity) {
                if n.0 == name {
                    return entity_to_ffi(entity);
                }
            }
        }
        FfiEntity(0)
    })
    .unwrap_or(FfiEntity(0))
}

/// Find all entities whose `GameTag` component matches `tag_ptr`/`tag_len`.
///
/// Writes matching entity handles into `out_buf` (up to `buf_len` entries).
/// Returns the **total** number of matching entities, which may exceed
/// `buf_len` -- callers can use this to detect truncation and retry with a
/// larger buffer.
///
/// If `out_buf` is null, only counts matches without writing anything.
///
/// # Safety
///
/// `tag_ptr` must point to `tag_len` bytes of valid UTF-8, or be null.
/// `out_buf` must point to at least `buf_len` writable `FfiEntity` slots, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_find_entities_by_tag(
    tag_ptr: *const u8,
    tag_len: i32,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    if tag_ptr.is_null() || tag_len < 0 {
        return 0;
    }
    let tag =
        match std::str::from_utf8(unsafe { std::slice::from_raw_parts(tag_ptr, tag_len as usize) })
        {
            Ok(s) => s,
            Err(_) => return 0,
        };

    with_world(|world| {
        let mut count = 0i32;
        for entity in world.all_entities() {
            if let Some(t) = world.get_component::<acacia_ecs::tags::GameTag>(entity) {
                if t.0 == tag {
                    if !out_buf.is_null() && count < buf_len {
                        unsafe {
                            *out_buf.add(count as usize) = entity_to_ffi(entity);
                        }
                    }
                    count += 1;
                }
            }
        }
        count
    })
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use crate::ffi::entity::acacia_entity_create;
    use crate::ffi::name::acacia_entity_set_name;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr, with_world_mut};

    fn setup() -> World {
        clear_world_ptr();
        let mut world = World::new();
        world.register_component::<acacia_ecs::tags::Name>("Name");
        world.register_component::<acacia_ecs::tags::GameTag>("GameTag");
        world
    }

    #[test]
    fn find_by_name_success() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let name = b"Player";
        unsafe { acacia_entity_set_name(entity, name.as_ptr(), name.len() as i32) };

        let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
        assert_eq!(found, entity);

        clear_world_ptr();
    }

    #[test]
    fn find_by_name_no_match_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let _entity = acacia_entity_create();
        let name = b"Ghost";
        let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
        assert_eq!(found, FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn find_by_name_null_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let found = unsafe { acacia_find_entity_by_name(std::ptr::null(), 0) };
        assert_eq!(found, FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn find_by_name_no_world_returns_zero() {
        clear_world_ptr();
        let name = b"anything";
        let found = unsafe { acacia_find_entity_by_name(name.as_ptr(), name.len() as i32) };
        assert_eq!(found, FfiEntity(0));
    }

    #[test]
    fn find_by_tag_success() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let e1 = acacia_entity_create();
        let e2 = acacia_entity_create();
        let _e3 = acacia_entity_create();

        with_world_mut(|w| {
            let ent1 = acacia_core::Entity::from(e1);
            let ent2 = acacia_core::Entity::from(e2);
            w.insert(ent1, acacia_ecs::tags::GameTag::new("Enemy"));
            w.insert(ent2, acacia_ecs::tags::GameTag::new("Enemy"));
        });

        let tag = b"Enemy";
        let mut buf = [FfiEntity(0); 8];
        let count = unsafe {
            acacia_find_entities_by_tag(
                tag.as_ptr(),
                tag.len() as i32,
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        assert_eq!(count, 2);
        assert!(buf[..2].contains(&e1));
        assert!(buf[..2].contains(&e2));

        clear_world_ptr();
    }

    #[test]
    fn find_by_tag_no_match_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let _entity = acacia_entity_create();
        let tag = b"Nonexistent";
        let count = unsafe {
            acacia_find_entities_by_tag(tag.as_ptr(), tag.len() as i32, std::ptr::null_mut(), 0)
        };
        assert_eq!(count, 0);

        clear_world_ptr();
    }

    #[test]
    fn find_by_tag_null_buffer_counts_only() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let e1 = acacia_entity_create();
        with_world_mut(|w| {
            let ent = acacia_core::Entity::from(e1);
            w.insert(ent, acacia_ecs::tags::GameTag::new("Ally"));
        });

        let tag = b"Ally";
        let count = unsafe {
            acacia_find_entities_by_tag(tag.as_ptr(), tag.len() as i32, std::ptr::null_mut(), 0)
        };
        assert_eq!(count, 1);

        clear_world_ptr();
    }

    #[test]
    fn find_by_tag_buffer_too_small_returns_total_count() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let e1 = acacia_entity_create();
        let e2 = acacia_entity_create();
        let e3 = acacia_entity_create();
        with_world_mut(|w| {
            w.insert(
                acacia_core::Entity::from(e1),
                acacia_ecs::tags::GameTag::new("T"),
            );
            w.insert(
                acacia_core::Entity::from(e2),
                acacia_ecs::tags::GameTag::new("T"),
            );
            w.insert(
                acacia_core::Entity::from(e3),
                acacia_ecs::tags::GameTag::new("T"),
            );
        });

        let tag = b"T";
        let mut buf = [FfiEntity(0); 1];
        let count = unsafe {
            acacia_find_entities_by_tag(
                tag.as_ptr(),
                tag.len() as i32,
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        assert_eq!(count, 3);
        assert_ne!(buf[0], FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn find_by_tag_null_tag_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let count =
            unsafe { acacia_find_entities_by_tag(std::ptr::null(), 0, std::ptr::null_mut(), 0) };
        assert_eq!(count, 0);

        clear_world_ptr();
    }

    #[test]
    fn find_by_tag_no_world_returns_zero() {
        clear_world_ptr();
        let tag = b"anything";
        let count = unsafe {
            acacia_find_entities_by_tag(tag.as_ptr(), tag.len() as i32, std::ptr::null_mut(), 0)
        };
        assert_eq!(count, 0);
    }
}
