use acacia_core::Color;
use acacia_ecs::{Component, World};
use acacia_ffi_abi::{In, Out};
use acacia_gizmos::{GizmoCommandEncoder, GizmoRenderer2D, GizmoRenderer3D};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;
use glam::{Vec2, Vec3};

use crate::*;

const STYLE: FfiGizmoRenderer = FfiGizmoRenderer {
    tint: Color::RED,
    layer_mask: 6,
    group: 101,
};

/// A color as C# memory may hold it, which no constructor made.
fn raw_color(channels: [f32; 4]) -> Color {
    // SAFETY: `Color` is four `f32` in order, and every bit pattern is one.
    unsafe { core::mem::transmute(channels) }
}

fn world_with<T: Component + Default>(name: &'static str) -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<T>(name);
    let entity = world.spawn();
    world.add_component(entity, T::default());
    (world, entity)
}

#[test]
fn registered_probe_exposes_both_renderers() {
    crate::register();
    let (mut world, flat) = world_with::<GizmoRenderer2D>("GizmoRenderer2D");
    world.register_component::<GizmoRenderer3D>("GizmoRenderer3D");
    let solid = world.spawn();
    world.add_component(solid, GizmoRenderer3D::default());
    assert_eq!(managed_component_exists(&world, flat, 99), Some(true));
    assert_eq!(managed_component_exists(&world, flat, 100), Some(false));
    assert_eq!(managed_component_exists(&world, solid, 99), Some(false));
    assert_eq!(managed_component_exists(&world, solid, 100), Some(true));
}

#[test]
fn a_2d_renderer_reads_back_its_style_and_takes_a_gizmo() {
    let (mut world, entity) = world_with::<GizmoRenderer2D>("GizmoRenderer2D");
    let id = FfiEntity::from(entity);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_gizmos_renderer2d_set(id, In::from(&STYLE)), StatusCode::Ok);
        let mut read = FfiGizmoRenderer { group: 0, ..STYLE };
        assert_eq!(acacia_gizmos_renderer2d_get(id, Out::from(&mut read)), StatusCode::Ok);
        assert_eq!(read, STYLE);

        let mut recording = GizmoCommandEncoder::new(true);
        recording.line_2d(Vec2::ZERO, Vec2::X, Color::WHITE);
        let bytes = recording.as_bytes();
        // SAFETY: `bytes` is a valid Rust slice.
        let status = unsafe { acacia_gizmos_renderer2d_set_gizmo(id, bytes.as_ptr(), bytes.len()) };
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| {
            let renderer = world.get_component::<GizmoRenderer2D>(entity).expect("a renderer");
            assert!(!renderer.gizmo().is_empty());
            assert_eq!(renderer.tint(), Color::RED);
        });
    })
    .expect("world scope");
}

#[test]
fn a_3d_renderer_refuses_a_bad_tint_and_a_bad_recording_and_empties() {
    let (mut world, entity) = world_with::<GizmoRenderer3D>("GizmoRenderer3D");
    let bare = world.spawn();
    let id = FfiEntity::from(entity);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_gizmos_renderer3d_set(id, In::from(&STYLE)), StatusCode::Ok);
        let bad = FfiGizmoRenderer {
            tint: raw_color([0.0, 1.5, 0.0, 1.0]),
            ..STYLE
        };
        assert_eq!(
            acacia_gizmos_renderer3d_set(id, In::from(&bad)),
            StatusCode::InvalidArgument
        );
        let mut read = FfiGizmoRenderer { group: 0, ..STYLE };
        assert_eq!(acacia_gizmos_renderer3d_get(id, Out::from(&mut read)), StatusCode::Ok);
        assert_eq!(read, STYLE);

        let mut recording = GizmoCommandEncoder::new(false);
        recording.line_3d(Vec3::ZERO, Vec3::X, Color::WHITE);
        let bytes = recording.as_bytes();
        let mut empty = || {
            scope.with_mut(|world| {
                let renderer = world.get_component::<GizmoRenderer3D>(entity).expect("a renderer");
                renderer.gizmo().is_empty()
            })
        };
        // SAFETY: `bytes` is a valid Rust slice.
        let set = |len| unsafe { acacia_gizmos_renderer3d_set_gizmo(id, bytes.as_ptr(), len) };
        assert_eq!(set(bytes.len()), StatusCode::Ok);
        assert!(!empty());
        assert_eq!(set(bytes.len() - 1), StatusCode::InvalidArgument);
        assert!(!empty(), "a refused recording changes nothing");
        assert_eq!(set(0), StatusCode::Ok);
        assert!(empty());

        let mut out = STYLE;
        assert_ne!(
            acacia_gizmos_renderer3d_get(FfiEntity::from(bare), Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(peek_last_error(), "entity does not have a GizmoRenderer3D component");
    })
    .expect("world scope");
}
