use super::*;

fn mesh_handle_with_indices(index_count: usize) -> Handle<Mesh> {
    let mesh = acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0]],
        indices: vec![0; index_count],
        ..Default::default()
    });
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, mesh);
    handle
}

#[test]
fn lod_mesh_draws_the_primary_mesh_at_level_zero_and_each_lod_mesh_after() {
    let filter = MeshFilter {
        mesh: mesh_handle_with_indices(3),
        runtime_mesh: None,
        lod_meshes: vec![
            mesh_handle_with_indices(30),
            mesh_handle_with_indices(60),
            mesh_handle_with_indices(90),
        ],
    };
    assert_eq!(filter.lod_mesh_handle(0).get().unwrap().index_count(), 3);
    assert_eq!(filter.lod_mesh_handle(1).get().unwrap().index_count(), 30);
    assert_eq!(filter.lod_mesh_handle(2).get().unwrap().index_count(), 60);
    assert_eq!(filter.lod_mesh_handle(3).get().unwrap().index_count(), 90);
}

#[test]
fn lod_mesh_falls_back_to_primary_when_empty() {
    let filter = MeshFilter {
        mesh: mesh_handle_with_indices(3),
        runtime_mesh: None,
        lod_meshes: Vec::new(),
    };
    assert_eq!(filter.lod_mesh_handle(0).get().unwrap().index_count(), 3);
    assert_eq!(filter.lod_mesh_handle(5).get().unwrap().index_count(), 3);
}

#[test]
fn lod_mesh_falls_back_to_primary_when_out_of_range() {
    let filter = MeshFilter {
        mesh: mesh_handle_with_indices(3),
        runtime_mesh: None,
        lod_meshes: vec![mesh_handle_with_indices(30)],
    };
    assert_eq!(filter.lod_mesh_handle(1).get().unwrap().index_count(), 30);
    assert_eq!(filter.lod_mesh_handle(2).get().unwrap().index_count(), 3);
}

#[test]
fn component_names_match_3d_public_api() {
    assert_eq!(MeshFilter::name(), "MeshFilter");
    assert_eq!(MeshRenderer::name(), "MeshRenderer");
    assert_eq!(BillboardRenderer::name(), "BillboardRenderer");
}

#[test]
fn billboard_indices_expand_per_quad() {
    assert_eq!(billboard_indices(2), vec![0, 1, 2, 2, 3, 0, 4, 5, 6, 6, 7, 4]);
}

#[test]
fn mesh_renderer_bake_layout_updates_through_engine_helpers() {
    let mut renderer = MeshRenderer::default();
    assert_eq!(renderer.global_illumination(), GlobalIllumination::ProbeVolumes);
    assert_eq!(renderer.lightmap_scale(), 1.0);
    crate::engine::set_mesh_renderer_global_illumination(&mut renderer, GlobalIllumination::Lightmap);
    crate::engine::set_mesh_renderer_lightmap_scale(&mut renderer, 2.5);
    assert_eq!(renderer.global_illumination(), GlobalIllumination::Lightmap);
    assert_eq!(renderer.lightmap_scale(), 2.5);
}

#[test]
fn a_billboard_refuses_a_size_that_is_not_finite_or_negative() {
    let mut billboard = crate::BillboardRenderer::default();
    let size = acacia_core::Vector2::new(0.0, 2.0);
    assert_eq!(billboard.set_size(size), Ok(()));
    for refused in [
        acacia_core::Vector2::new(-1.0, 1.0),
        acacia_core::Vector2::new(1.0, -1.0),
        acacia_core::Vector2::new(f32::NAN, 1.0),
    ] {
        assert_eq!(
            billboard.set_size(refused),
            Err(crate::BillboardRendererError::InvalidSize)
        );
    }
    assert_eq!(billboard.size(), size);
    assert_eq!(
        crate::engine::billboard_renderer_error_code(crate::BillboardRendererError::InvalidSize),
        0
    );
}

#[test]
fn a_new_mesh_renderer_names_no_material() {
    assert!(MeshRenderer::default().material().is_nil());
}
