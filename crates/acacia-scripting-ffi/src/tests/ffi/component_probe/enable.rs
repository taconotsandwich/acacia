use super::*;
use acacia_scripting_core::ffi::world_ptr::enter_world_ptr;
use acacia_scripting_core::script_commands::{self, DeferredCommandScope};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

fn read_enabled(entity: FfiEntity) -> bool {
    let mut enabled = FfiBool::FALSE;
    assert_eq!(
        unsafe { acacia_component_get_enabled(entity, TRANSFORM_3D_KIND, &mut enabled) },
        StatusCode::Ok
    );
    enabled.into()
}

#[test]
fn component_enable_is_independent_of_entity_activity_and_presence() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    world.set_active(entity, false);
    let _context = enter_world_ptr(&mut world).unwrap();
    let ffi = FfiEntity::from(entity);
    assert!(read_enabled(ffi));
    assert_eq!(
        acacia_component_set_enabled(ffi, TRANSFORM_3D_KIND, FfiBool::FALSE),
        StatusCode::Ok
    );
    assert!(!read_enabled(ffi));
    assert!(!world.is_component_enabled::<LocalTransform3D>(entity));
    assert!(!world.is_active_in_hierarchy(entity));
    assert_eq!(
        acacia_component_exists(ffi, TRANSFORM_3D_KIND),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_component_set_enabled(ffi, 999, FfiBool::TRUE),
        StatusCode::InvalidArgument
    );
    let bare = world.spawn();
    assert_eq!(
        acacia_component_set_enabled(bare.into(), TRANSFORM_3D_KIND, FfiBool::TRUE),
        StatusCode::ComponentNotFound
    );
    world.despawn(entity);
    assert_eq!(
        acacia_component_set_enabled(ffi, TRANSFORM_3D_KIND, FfiBool::TRUE),
        StatusCode::EntityDead
    );
}

#[test]
fn deferred_component_enable_reads_writes_and_waits_for_flush() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let _context = enter_world_ptr(&mut world).unwrap();
    let scope = unsafe { DeferredCommandScope::enter_raw(&mut world) };
    script_commands::begin_script_overlay();
    let ffi = FfiEntity::from(entity);
    assert_eq!(
        acacia_component_set_enabled(ffi, TRANSFORM_3D_KIND, FfiBool::FALSE),
        StatusCode::Ok
    );
    assert!(!read_enabled(ffi));
    assert!(world.is_component_enabled::<LocalTransform3D>(entity));
    assert_eq!(
        acacia_component_set_enabled(ffi, TRANSFORM_3D_KIND, FfiBool::TRUE),
        StatusCode::Ok
    );
    assert!(read_enabled(ffi));
    assert_eq!(
        acacia_component_set_enabled(ffi, TRANSFORM_3D_KIND, FfiBool::FALSE),
        StatusCode::Ok
    );
    scope.commit();
    script_commands::flush_core_commands(&mut world);
    script_commands::end_script_overlay();
    assert!(!world.is_component_enabled::<LocalTransform3D>(entity));
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn line_and_trail_enable_use_the_common_component_api() {
    let mut world = World::new();
    world.register_component::<acacia_line::LineRendererData>("LineRendererData");
    world.register_component::<acacia_line::TrailRendererData>("TrailRendererData");
    let entity = world.spawn();
    world.add_component(entity, acacia_line::LineRendererData::default());
    world.add_component(entity, acacia_line::TrailRendererData::default());
    let _context = enter_world_ptr(&mut world).unwrap();
    for kind in [16, 17] {
        let mut enabled = FfiBool::FALSE;
        assert_eq!(
            unsafe { acacia_component_get_enabled(entity.into(), kind, &mut enabled) },
            StatusCode::Ok
        );
        assert!(bool::from(enabled));
        assert_eq!(
            acacia_component_set_enabled(entity.into(), kind, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_component_get_enabled(entity.into(), kind, &mut enabled) },
            StatusCode::Ok
        );
        assert!(!bool::from(enabled));
        assert_eq!(acacia_component_exists(entity.into(), kind), StatusCode::Ok);
    }
    assert!(!world.is_component_enabled::<acacia_line::LineRendererData>(entity));
    assert!(!world.is_component_enabled::<acacia_line::TrailRendererData>(entity));
}
