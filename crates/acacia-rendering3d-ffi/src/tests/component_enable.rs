use acacia_ecs::World;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{self, DeferredCommandScope};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
use acacia_scripting_ffi::ffi::component_probe::{
    acacia_component_exists, acacia_component_get_enabled, acacia_component_set_enabled,
};

fn get_enabled(entity: FfiEntity, kind: u32, output: &mut FfiBool) -> StatusCode {
    acacia_component_get_enabled(entity, kind, Out::from(output))
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn deferred_camera_enablement_preserves_data_and_node_activity() {
    crate::register();
    use acacia_render3d::Camera3D;
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let entity = world.spawn();
    world.add_component(entity, Camera3D::default());
    world.set_active(entity, false);
    enter_world(&mut world, |scope| {
        let commands =
            scope.with_mut(|world| DeferredCommandScope::enter_without_write_access(world));
        script_commands::begin_script_overlay();
        for enabled in [false, true, false] {
            assert_eq!(
                acacia_component_set_enabled(entity.into(), 12, enabled.into()),
                StatusCode::Ok
            );
            let mut output = FfiBool::FALSE;
            assert_eq!(get_enabled(entity.into(), 12, &mut output), StatusCode::Ok);
            assert_eq!(bool::from(output), enabled);
            scope.with_mut(|world| assert!(world.is_component_enabled::<Camera3D>(entity)));
        }
        commands.commit();
        scope.with_mut(script_commands::flush_core_commands);
        script_commands::end_script_overlay();
        scope.with_mut(|world| assert!(!world.is_component_enabled::<Camera3D>(entity)));
        scope.with_mut(|world| assert!(world.get_component::<Camera3D>(entity).is_some()));
        scope.with_mut(|world| assert!(!world.is_active_in_hierarchy(entity)));
    })
    .expect("no world is bound");
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit the FFI sets"
)]
fn line_and_trail_enable_use_the_common_component_api() {
    crate::register();
    let mut world = World::new();
    world.register_component::<acacia_line::LineRendererData>("LineRendererData");
    world.register_component::<acacia_line::TrailRendererData>("TrailRendererData");
    let entity = world.spawn();
    world.add_component(entity, acacia_line::LineRendererData::default());
    world.add_component(entity, acacia_line::TrailRendererData::default());
    enter_world(&mut world, |scope| {
        for kind in [16, 17] {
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
            assert_eq!(acacia_component_exists(entity.into(), kind), StatusCode::Ok);
        }
        scope.with_mut(|world| {
            assert!(!world.is_component_enabled::<acacia_line::LineRendererData>(entity))
        });
        scope.with_mut(|world| {
            assert!(!world.is_component_enabled::<acacia_line::TrailRendererData>(entity))
        });
    })
    .expect("no world is bound");
}
