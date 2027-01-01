//! Integration tests for the bake-progress callback. Bakes a small flat
//! quad with a callback that records every reported stage, then asserts
//! the sequence and fraction monotonicity.

use acacia_core::Vector3;
use std::sync::{Arc, Mutex};

use acacia_navigation::agent_type::AgentType;
use acacia_navigation3d::BakeSurface;
use acacia_navigation3d::bake::{BakeStage, NavMeshBakeSettings3D, NavMeshBuilder3D};

fn small_quad_builder() -> NavMeshBuilder3D {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface {
        vertices: vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 10.0),
            Vector3::new(0.0, 0.0, 10.0),
        ],
        // Upward-facing winding in glam's right-handed coordinate system.
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    });
    builder
}

fn small_quad_settings() -> NavMeshBakeSettings3D {
    NavMeshBakeSettings3D {
        cell_size: 1.0,
        cell_height: 0.2,
        min_region_area: 4,
        merge_region_area: 8,
        max_edge_length: 12.0,
        max_simplification_error: 1.3,
        max_verts_per_poly: 6,
        detail_sample_distance: 6.0,
        detail_sample_max_error: 1.0,
        bounds: None,
        two_sided_surfaces: false,
    }
}

#[test]
fn progress_callback_observes_all_five_stages_plus_complete() {
    let stages: Arc<Mutex<Vec<BakeStage>>> = Arc::new(Mutex::new(Vec::new()));
    let stages_for_cb = Arc::clone(&stages);
    let builder = acacia_navigation3d::engine::builder_with_progress_callback(
        small_quad_builder(),
        Box::new(move |p| {
            stages_for_cb.lock().unwrap().push(p.stage);
        }),
    );
    let mesh = acacia_navigation3d::engine::builder_bake(&builder, &AgentType::default(), &small_quad_settings())
        .expect("bake should succeed");
    assert!(!mesh.polygons().is_empty(), "bake should produce polygons");
    let observed = stages.lock().unwrap().clone();
    assert_eq!(
        observed,
        vec![
            BakeStage::Voxelize,
            BakeStage::BuildRegions,
            BakeStage::TraceContours,
            BakeStage::PolygonMesh,
            BakeStage::DetailMesh,
            BakeStage::Complete,
        ],
        "all six progress events should fire in pipeline order"
    );
}

#[test]
fn progress_callback_fractions_are_monotonically_increasing() {
    let fractions: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
    let fractions_for_cb = Arc::clone(&fractions);
    let builder = acacia_navigation3d::engine::builder_with_progress_callback(
        small_quad_builder(),
        Box::new(move |p| {
            fractions_for_cb.lock().unwrap().push(p.fraction);
        }),
    );
    let _ = acacia_navigation3d::engine::builder_bake(&builder, &AgentType::default(), &small_quad_settings())
        .expect("bake should succeed");
    let observed = fractions.lock().unwrap().clone();
    for pair in observed.windows(2) {
        assert!(pair[1] > pair[0], "fractions must be strictly increasing: {observed:?}");
    }
    assert_eq!(observed[0], 0.0);
    assert_eq!(observed.last(), Some(&1.0));
}

#[test]
fn bake_async_progress_callback_runs_on_worker_thread() {
    let main_thread = std::thread::current().id();
    let worker_thread: Arc<Mutex<Option<std::thread::ThreadId>>> = Arc::new(Mutex::new(None));
    let worker_for_cb = Arc::clone(&worker_thread);
    let builder = acacia_navigation3d::engine::builder_with_progress_callback(
        small_quad_builder(),
        Box::new(move |_p| {
            let mut slot = worker_for_cb.lock().unwrap();
            if slot.is_none() {
                *slot = Some(std::thread::current().id());
            }
        }),
    );
    let handle =
        acacia_navigation3d::engine::builder_bake_async(&builder, &AgentType::default(), &small_quad_settings());
    let _ = handle.wait().expect("async bake should succeed");
    let observed = *worker_thread.lock().unwrap();
    assert!(observed.is_some(), "callback should have fired at least once");
    assert_ne!(
        observed.unwrap(),
        main_thread,
        "callback must run on the worker thread, not the caller thread"
    );
}

#[test]
fn bake_without_callback_succeeds_silently() {
    // Sanity check: omitting the callback must not break the bake.
    let mesh =
        acacia_navigation3d::engine::builder_bake(&small_quad_builder(), &AgentType::default(), &small_quad_settings())
            .expect("bake should succeed without progress callback");
    assert!(!mesh.polygons().is_empty());
}
