use super::*;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{self, DeferredCommandScope};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

/// Read the enable bit through the export; `output` keeps its value when the
/// export fails.
fn get_enabled(entity: FfiEntity, kind: u32, output: &mut FfiBool) -> StatusCode {
    acacia_component_get_enabled(entity, kind, Out::from(output))
}

#[test]
fn transform_enablement_is_rejected_immediately_and_when_deferred() {
    let mut world = World::new();
    let id = world.register_component::<LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    enter_world(&mut world, |scope| {
        let ffi = FfiEntity::from(entity);
        for deferred in [false, true] {
            let commands = deferred.then(|| {
                scope.with_mut(|world| DeferredCommandScope::enter_without_write_access(world))
            });
            script_commands::begin_script_overlay();
            for enabled in [FfiBool::FALSE, FfiBool::TRUE] {
                let mut output = FfiBool::TRUE;
                assert_eq!(
                    get_enabled(ffi, TRANSFORM_3D_KIND, &mut output),
                    StatusCode::InvalidArgument
                );
                assert!(bool::from(output));
                assert_eq!(
                    acacia_component_set_enabled(ffi, TRANSFORM_3D_KIND, enabled),
                    StatusCode::InvalidArgument
                );
                assert_eq!(
                    script_commands::overlay_get_component_enabled(entity, id),
                    None
                );
            }
            if let Some(commands) = commands {
                commands.commit();
            }
            scope.with_mut(script_commands::flush_core_commands);
            script_commands::end_script_overlay();
            scope.with_mut(|world| {
                assert!(world.get_component::<LocalTransform3D>(entity).is_some());
                assert!(world.is_active_in_hierarchy(entity));
            });
        }
        assert_eq!(
            acacia_component_set_enabled(ffi, 999, FfiBool::TRUE),
            StatusCode::InvalidArgument
        );
        let bare = scope.with_mut(|world| world.spawn());
        assert_eq!(
            acacia_component_set_enabled(bare.into(), TRANSFORM_3D_KIND, FfiBool::TRUE),
            StatusCode::ComponentNotFound
        );
        scope.with_mut(|world| world.despawn(entity));
        assert_eq!(
            acacia_component_set_enabled(ffi, TRANSFORM_3D_KIND, FfiBool::TRUE),
            StatusCode::EntityDead
        );
    })
    .expect("no world is bound");
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn zone_enablement_uses_the_common_component_api<Z>(name: &'static str, kind: u32)
where
    Z: acacia_ecs::EnableableComponent + Default,
{
    let mut world = World::new();
    world.register_component::<Z>(name);
    let entity = world.spawn();
    world.add_component(entity, Z::default());
    enter_world(&mut world, |scope| {
        let mut enabled = FfiBool::FALSE;
        assert_eq!(
            get_enabled(entity.into(), kind, &mut enabled),
            StatusCode::Ok
        );
        assert!(bool::from(enabled));
        assert_eq!(
            acacia_component_set_enabled(entity.into(), kind, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert_eq!(
            get_enabled(entity.into(), kind, &mut enabled),
            StatusCode::Ok
        );
        assert!(!bool::from(enabled));
        scope.with_mut(|world| assert!(!world.is_component_enabled::<Z>(entity)));
        scope.with_mut(|world| assert!(world.get_component::<Z>(entity).is_some()));
    })
    .expect("no world is bound");
}

#[test]
fn zone3d_enablement_uses_the_common_component_api() {
    zone_enablement_uses_the_common_component_api::<acacia_zone::Zone3D>("Zone3D", ZONE_3D_KIND);
}

#[cfg(feature = "dimension-2d")]
#[test]
fn zone2d_enablement_uses_the_common_component_api() {
    zone_enablement_uses_the_common_component_api::<acacia_zone::Zone2D>("Zone2D", ZONE_2D_KIND);
}

#[test]
fn null_outputs_name_the_argument() {
    use acacia_scripting_core::error_buffer::peek_last_error;
    let entity = FfiEntity::from(World::new().spawn());
    assert_eq!(
        acacia_component_get_enabled(entity, 12, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_enabled: null pointer");
    assert_eq!(
        acacia_component_first(entity, COMPONENT_CATEGORY, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_kind: null pointer");
    assert_eq!(
        acacia_component_count(entity, COMPONENT_CATEGORY, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_count: null pointer");
    assert_eq!(
        acacia_component_at(entity, COMPONENT_CATEGORY, 0, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_kind: null pointer");
}
