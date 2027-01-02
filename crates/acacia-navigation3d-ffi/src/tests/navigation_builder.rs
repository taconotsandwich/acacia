use std::ffi::c_void;
use std::sync::{Arc, Mutex};

use acacia_ecs::World;
use acacia_navigation_ffi::status::{FFI_ERROR, FFI_TRUE};
use acacia_navigation3d::NavigationWorld3D;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiBool, FfiQuat, FfiVec3, StatusCode};

use crate::bake_tiled::FfiNavMeshBakeSettings3D;
use crate::navigation_builder::{
    acacia_nav3d_bake_handle_destroy, acacia_nav3d_bake_handle_is_complete, acacia_nav3d_bake_handle_try_take,
    acacia_nav3d_builder_add_area_modifier, acacia_nav3d_builder_add_obstacle, acacia_nav3d_builder_add_off_mesh_link,
    acacia_nav3d_builder_add_surface, acacia_nav3d_builder_bake, acacia_nav3d_builder_bake_async,
    acacia_nav3d_builder_bake_tiled, acacia_nav3d_builder_clear, acacia_nav3d_builder_create,
    acacia_nav3d_builder_destroy, acacia_nav3d_builder_rebake_region, acacia_nav3d_builder_set_progress_callback,
};
use acacia_navigation::agent_type::NavAgentTypeId;

#[test]
fn create_returns_nonzero_handle() {
    let h = acacia_nav3d_builder_create();
    assert_ne!(h, 0);
    assert!(acacia_nav3d_builder_destroy(h));
}

#[test]
fn destroy_invalid_handle_returns_false() {
    assert!(!acacia_nav3d_builder_destroy(0));
    assert!(!acacia_nav3d_builder_destroy(u64::MAX));
}

#[test]
fn clear_invalid_handle_returns_false() {
    assert!(!acacia_nav3d_builder_clear(0));
    assert!(!acacia_nav3d_builder_clear(u64::MAX));
}

#[test]
fn add_surface_rejects_zero_counts() {
    let h = acacia_nav3d_builder_create();
    // SAFETY: null buffers with zero counts are empty buffers.
    unsafe {
        assert!(!acacia_nav3d_builder_add_surface(
            h,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            0
        ));
    }
    assert!(acacia_nav3d_builder_destroy(h));
}

#[test]
fn add_surface_rejects_invalid_handle() {
    let verts = [FfiVec3 { x: 0.0, y: 0.0, z: 0.0 }; 3];
    let indices = [0u32, 1, 2];
    // SAFETY: `verts` and `indices` are readable for their lengths.
    unsafe {
        assert!(!acacia_nav3d_builder_add_surface(
            0,
            verts.as_ptr(),
            verts.len() as u32,
            indices.as_ptr(),
            indices.len() as u32,
            u8::MAX
        ));
    }
}

#[test]
fn add_surface_null_vertices_with_count_reports_the_argument() {
    let h = acacia_nav3d_builder_create();
    let indices = [0u32, 1, 2];
    // SAFETY: the null vertex buffer is rejected before any read; `indices` is readable.
    let added = unsafe {
        acacia_nav3d_builder_add_surface(h, std::ptr::null(), 3, indices.as_ptr(), indices.len() as u32, u8::MAX)
    };
    assert!(!added);
    assert_eq!(peek_last_error(), "vertices_ptr: null pointer with length 3");
    assert!(acacia_nav3d_builder_destroy(h));
}

#[test]
fn add_obstacle_validates_box_cylinder_and_transform() {
    let h = acacia_nav3d_builder_create();
    let zero = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
    let one = FfiVec3 { x: 1.0, y: 1.0, z: 1.0 };
    let identity = FfiQuat {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };
    assert!(!acacia_nav3d_builder_add_obstacle(0, 0, one, 0.0, 0.0, zero, identity));
    assert!(!acacia_nav3d_builder_add_obstacle(h, 0, zero, 0.0, 0.0, zero, identity));
    assert!(!acacia_nav3d_builder_add_obstacle(h, 1, zero, 0.0, 1.0, zero, identity));
    assert!(!acacia_nav3d_builder_add_obstacle(h, 1, zero, 1.0, 0.0, zero, identity));
    assert!(!acacia_nav3d_builder_add_obstacle(
        h,
        1,
        zero,
        f32::NAN,
        1.0,
        zero,
        identity
    ));
    assert!(!acacia_nav3d_builder_add_obstacle(h, 2, one, 1.0, 1.0, zero, identity));
    assert!(acacia_nav3d_builder_add_obstacle(h, 0, one, 0.0, 0.0, zero, identity));
    assert!(acacia_nav3d_builder_add_obstacle(h, 1, zero, 0.5, 1.0, zero, identity));
    assert!(acacia_nav3d_builder_destroy(h));
}

#[test]
fn add_area_modifier_validates_box_sphere_and_transform() {
    let h = acacia_nav3d_builder_create();
    let zero = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
    let one = FfiVec3 { x: 1.0, y: 1.0, z: 1.0 };
    let nan = FfiVec3 {
        x: f32::NAN,
        y: 1.0,
        z: 1.0,
    };
    let identity = FfiQuat {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };
    assert!(!acacia_nav3d_builder_add_area_modifier(
        h, 1, 0, nan, 0.0, zero, identity
    ));
    assert!(!acacia_nav3d_builder_add_area_modifier(
        h, 1, 1, zero, 0.0, zero, identity
    ));
    assert!(!acacia_nav3d_builder_add_area_modifier(
        h, 1, 2, one, 1.0, zero, identity
    ));
    assert!(!acacia_nav3d_builder_add_area_modifier(
        h, 64, 0, one, 0.0, zero, identity
    ));
    assert!(acacia_nav3d_builder_add_area_modifier(
        h, 1, 0, one, 0.0, zero, identity
    ));
    assert!(acacia_nav3d_builder_add_area_modifier(
        h, 2, 1, zero, 2.5, zero, identity
    ));
    assert!(acacia_nav3d_builder_destroy(h));
}

#[test]
fn add_off_mesh_link_validates_width_and_tag() {
    let h = acacia_nav3d_builder_create();
    let start = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };
    let end = FfiVec3 { x: 1.0, y: 0.0, z: 0.0 };
    let tag = b"jump";
    // SAFETY: empty tag uses null with len 0; non-empty tag points to valid UTF-8 bytes.
    unsafe {
        assert!(!acacia_nav3d_builder_add_off_mesh_link(
            h,
            start,
            end,
            0.0,
            FfiBool::FALSE,
            2,
            std::ptr::null(),
            0
        ));
        assert!(!acacia_nav3d_builder_add_off_mesh_link(
            h,
            start,
            end,
            f32::NAN,
            FfiBool::FALSE,
            2,
            std::ptr::null(),
            0
        ));
        assert!(acacia_nav3d_builder_add_off_mesh_link(
            h,
            start,
            end,
            0.5,
            FfiBool::TRUE,
            2,
            tag.as_ptr(),
            tag.len() as u32
        ));
        assert!(acacia_nav3d_builder_add_off_mesh_link(
            h,
            start,
            end,
            0.5,
            FfiBool(2),
            2,
            std::ptr::null(),
            0
        ));
    }
    assert!(acacia_nav3d_builder_destroy(h));
}

#[test]
fn bake_and_rebake_region_load_into_navigation_world() {
    let h = acacia_nav3d_builder_create();
    let verts = [
        FfiVec3 { x: 0.0, y: 0.0, z: 0.0 },
        FfiVec3 {
            x: 16.0,
            y: 0.0,
            z: 0.0,
        },
        FfiVec3 {
            x: 16.0,
            y: 0.0,
            z: 16.0,
        },
        FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 16.0,
        },
    ];
    let indices: [u32; 6] = [0, 2, 1, 0, 3, 2];
    // SAFETY: `verts` and `indices` are readable for their lengths.
    unsafe {
        assert!(acacia_nav3d_builder_add_surface(
            h,
            verts.as_ptr(),
            verts.len() as u32,
            indices.as_ptr(),
            indices.len() as u32,
            u8::MAX
        ));
    }
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_nav3d_builder_rebake_region(
                h,
                default_settings(),
                0,
                FfiVec3 {
                    x: 2.0,
                    y: -1.0,
                    z: 2.0
                },
                FfiVec3 { x: 8.0, y: 2.0, z: 8.0 }
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_nav3d_builder_bake(h, default_settings(), 0), StatusCode::Ok);
        let gen_after_bake = scope.with_mut(|w| {
            w.resource::<NavigationWorld3D>()
                .nav_mesh_generation(NavAgentTypeId::new(0))
        });
        assert_eq!(gen_after_bake, 1);

        assert_eq!(
            acacia_nav3d_builder_rebake_region(
                h,
                default_settings(),
                0,
                FfiVec3 {
                    x: 2.0,
                    y: -1.0,
                    z: 2.0
                },
                FfiVec3 { x: 8.0, y: 2.0, z: 8.0 }
            ),
            StatusCode::Ok
        );
        let gen_after_rebake = scope.with_mut(|w| {
            w.resource::<NavigationWorld3D>()
                .nav_mesh_generation(NavAgentTypeId::new(0))
        });
        assert_eq!(gen_after_rebake, 2);
    })
    .expect("world pointer set");
    assert!(acacia_nav3d_builder_destroy(h));
}

#[test]
fn bake_tiled_rejects_invalid_handle() {
    assert_eq!(acacia_nav3d_builder_bake_tiled(0, default_settings(), 32.0, 0), 0);
    assert_eq!(
        acacia_nav3d_builder_bake_tiled(u64::MAX, default_settings(), 32.0, 0),
        0
    );
}

#[test]
fn bake_tiled_rejects_bad_tile_size() {
    let h = acacia_nav3d_builder_create();
    assert_eq!(acacia_nav3d_builder_bake_tiled(h, default_settings(), 0.0, 0), 0);
    assert_eq!(acacia_nav3d_builder_bake_tiled(h, default_settings(), -1.0, 0), 0);
    assert_eq!(acacia_nav3d_builder_bake_tiled(h, default_settings(), f32::NAN, 0), 0);
    assert!(acacia_nav3d_builder_destroy(h));
}

/// End-to-end smoke: stage a 32x32m flat surface, bake at 16m tile size,
/// expect a non-zero iterator handle with a positive tile count.
#[test]
fn bake_tiled_round_trip() {
    use crate::bake_tiled::{acacia_nav3d_bake_tiled_count, acacia_nav3d_bake_tiled_destroy};
    let h = acacia_nav3d_builder_create();
    let verts = [
        FfiVec3 { x: 0.0, y: 0.0, z: 0.0 },
        FfiVec3 {
            x: 32.0,
            y: 0.0,
            z: 0.0,
        },
        FfiVec3 {
            x: 32.0,
            y: 0.0,
            z: 32.0,
        },
        FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 32.0,
        },
    ];
    let indices: [u32; 6] = [0, 2, 1, 0, 3, 2];
    // SAFETY: `verts` and `indices` are readable for their lengths.
    unsafe {
        assert!(acacia_nav3d_builder_add_surface(
            h,
            verts.as_ptr(),
            verts.len() as u32,
            indices.as_ptr(),
            indices.len() as u32,
            u8::MAX
        ));
    }
    let iter_handle = acacia_nav3d_builder_bake_tiled(h, default_settings(), 16.0, 0);
    assert_ne!(iter_handle, 0);
    let count = acacia_nav3d_bake_tiled_count(iter_handle);
    assert!(count > 0, "expected positive tile count, got {count}");
    assert!(acacia_nav3d_bake_tiled_destroy(iter_handle));
    assert!(acacia_nav3d_builder_destroy(h));
}

/// A builder with a flat 16x16m square staged.
fn square_builder() -> u64 {
    let h = acacia_nav3d_builder_create();
    let corner = |x, z| FfiVec3 { x, y: 0.0, z };
    let verts = [
        corner(0.0, 0.0),
        corner(16.0, 0.0),
        corner(16.0, 16.0),
        corner(0.0, 16.0),
    ];
    let indices: [u32; 6] = [0, 2, 1, 0, 3, 2];
    // SAFETY: `verts` and `indices` are readable for their lengths.
    unsafe {
        assert!(acacia_nav3d_builder_add_surface(
            h,
            verts.as_ptr(),
            verts.len() as u32,
            indices.as_ptr(),
            indices.len() as u32,
            u8::MAX
        ));
    }
    h
}

/// A tiled bake keeps the configured radius of its agent type away from the
/// obstacles, as the whole-mesh bake does.
#[test]
fn bake_tiled_uses_the_agent_type_of_the_settings() {
    use crate::bake_tiled::{acacia_nav3d_bake_tiled_count, acacia_nav3d_bake_tiled_destroy};
    use acacia_navigation::agent_type::AgentType;
    use acacia_navigation::settings::NavigationSettings;

    let wide = NavAgentTypeId::new(7);
    let mut world = World::new();
    world.insert_resource(NavigationSettings {
        agent_types: vec![AgentType {
            id: wide,
            radius: 9.0,
            ..AgentType::default()
        }],
        ..NavigationSettings::default()
    });
    let h = square_builder();
    let extents = FfiVec3 { x: 1.0, y: 1.0, z: 1.0 };
    let middle = FfiVec3 { x: 8.0, y: 0.0, z: 8.0 };
    let upright = FfiQuat {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };
    assert!(acacia_nav3d_builder_add_obstacle(
        h, 0, extents, 0.0, 0.0, middle, upright
    ));
    enter_world(&mut world, |_| {
        let usual = acacia_nav3d_builder_bake_tiled(h, default_settings(), 16.0, 0);
        assert!(acacia_nav3d_bake_tiled_count(usual) > 0);
        assert!(acacia_nav3d_bake_tiled_destroy(usual));

        let tiles = acacia_nav3d_builder_bake_tiled(h, default_settings(), 16.0, wide.value());
        assert!(
            acacia_nav3d_bake_tiled_count(tiles) <= 0,
            "an agent that wide has nowhere to stand around the obstacle"
        );
        acacia_nav3d_bake_tiled_destroy(tiles);
    });
    assert!(acacia_nav3d_builder_destroy(h));
}

#[test]
fn a_refused_bake_keeps_its_reason_until_the_next_bake() {
    use crate::bake_error::acacia_nav3d_bake_last_error;
    use crate::bake_tiled::acacia_nav3d_bake_tiled_destroy;

    let empty = acacia_nav3d_builder_create();
    assert_eq!(acacia_nav3d_builder_bake_tiled(empty, default_settings(), 16.0, 0), 0);
    assert_eq!(acacia_nav3d_bake_last_error(), 0, "no geometry");

    let square = square_builder();
    let mut settings = default_settings();
    settings.cell_size = -1.0;
    assert_eq!(acacia_nav3d_builder_bake_tiled(square, settings, 16.0, 0), 0);
    assert_eq!(acacia_nav3d_bake_last_error(), 2, "invalid settings");

    let tiles = acacia_nav3d_builder_bake_tiled(square, default_settings(), 16.0, 0);
    assert_ne!(tiles, 0);
    assert_eq!(acacia_nav3d_bake_last_error(), u8::MAX);
    assert!(acacia_nav3d_bake_tiled_destroy(tiles));
    assert!(acacia_nav3d_builder_destroy(empty));
    assert!(acacia_nav3d_builder_destroy(square));
}

#[derive(Default)]
struct ProgressRecorder {
    events: Mutex<Vec<(u8, f32)>>,
    released: std::sync::atomic::AtomicUsize,
}

unsafe extern "C" fn record_progress(context: *mut c_void, stage: u8, fraction: f32) {
    // SAFETY: `context` was created by `Arc::into_raw` for `ProgressRecorder`.
    let recorder = unsafe { &*(context as *const ProgressRecorder) };
    recorder.events.lock().unwrap().push((stage, fraction));
}

unsafe extern "C" fn release_progress(context: *mut c_void) {
    // SAFETY: `context` was created by `Arc::into_raw` and is released once.
    let recorder = unsafe { Arc::from_raw(context as *const ProgressRecorder) };
    recorder.released.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

#[test]
fn progress_callback_and_bake_async_complete_and_release_context_once() {
    let h = acacia_nav3d_builder_create();
    // SAFETY: each call passes an invalid handle or null callback/context so
    // the function rejects it before dereferencing or taking ownership.
    unsafe {
        assert!(!acacia_nav3d_builder_set_progress_callback(
            0,
            Some(record_progress),
            Some(release_progress),
            std::ptr::dangling_mut::<c_void>()
        ));
        assert!(!acacia_nav3d_builder_set_progress_callback(
            h,
            None,
            Some(release_progress),
            std::ptr::dangling_mut::<c_void>()
        ));
        assert!(!acacia_nav3d_builder_set_progress_callback(
            h,
            Some(record_progress),
            Some(release_progress),
            std::ptr::null_mut()
        ));
    }

    let recorder = Arc::new(ProgressRecorder::default());
    let raw_ctx = Arc::into_raw(Arc::clone(&recorder)) as *mut c_void;
    // SAFETY: `record_progress` and `release_progress` match `raw_ctx`.
    assert!(unsafe {
        acacia_nav3d_builder_set_progress_callback(h, Some(record_progress), Some(release_progress), raw_ctx)
    });

    let verts = [
        FfiVec3 { x: 0.0, y: 0.0, z: 0.0 },
        FfiVec3 {
            x: 16.0,
            y: 0.0,
            z: 0.0,
        },
        FfiVec3 {
            x: 16.0,
            y: 0.0,
            z: 16.0,
        },
        FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 16.0,
        },
    ];
    let indices: [u32; 6] = [0, 2, 1, 0, 3, 2];
    // SAFETY: `verts` and `indices` are readable for their lengths.
    unsafe {
        assert!(acacia_nav3d_builder_add_surface(
            h,
            verts.as_ptr(),
            verts.len() as u32,
            indices.as_ptr(),
            indices.len() as u32,
            u8::MAX
        ));
    }

    let mut world = World::new();
    enter_world(&mut world, |_| {
        let bake_handle = acacia_nav3d_builder_bake_async(h, default_settings(), 0);
        assert_ne!(bake_handle, 0);
        // Destroy the builder while the background bake may still be running;
        // the callback's Arc must keep `recorder` alive until the worker ends.
        assert!(acacia_nav3d_builder_destroy(h));

        while acacia_nav3d_bake_handle_is_complete(bake_handle) != FFI_TRUE {
            std::thread::yield_now();
        }
        assert_eq!(acacia_nav3d_bake_handle_try_take(bake_handle), StatusCode::Ok);
        assert_eq!(recorder.released.load(std::sync::atomic::Ordering::SeqCst), 1);
        // Handle was consumed and removed.
        assert_eq!(acacia_nav3d_bake_handle_is_complete(bake_handle), FFI_ERROR);
        acacia_nav3d_bake_handle_destroy(bake_handle);
    })
    .expect("world bound");

    assert!(
        acacia_navigation3d::engine::nav_mesh_stats(&world.resource::<NavigationWorld3D>(), NavAgentTypeId::new(0))
            .is_some_and(|stats| stats.polygon_count > 0)
    );
    let events = recorder.events.lock().unwrap().clone();
    assert_eq!(events.len(), 6);
    assert_eq!(events.first().map(|e| e.0), Some(0));
    assert_eq!(events.last().map(|e| e.0), Some(5));
}

fn default_settings() -> FfiNavMeshBakeSettings3D {
    FfiNavMeshBakeSettings3D {
        cell_size: 1.0,
        cell_height: 0.2,
        min_region_area: 4,
        merge_region_area: 8,
        max_edge_length: 12.0,
        max_simplification_error: 1.3,
        max_verts_per_poly: 6,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        detail_sample_distance: 6.0,
        detail_sample_max_error: 1.0,
        two_sided_surfaces: 0,
        _pad3: 0,
        _pad4: 0,
        _pad5: 0,
    }
}
