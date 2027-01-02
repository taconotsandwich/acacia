use acacia_app::RenderLayerMask;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_ecs::World;
use glam::{Mat4, Vec3};

use super::*;
use crate::pipeline::CameraRenderers;

#[test]
fn culling_params_defaults_and_builders() {
    let view = Mat4::from_translation(Vec3::new(0.0, 0.0, -5.0));
    let proj = Mat4::from_scale(Vec3::new(1.0, 2.0, 0.5));
    let cam = Entity::new(7, 2);

    let default_params = CullingParams::new(view.to_script(), proj.to_script());
    assert_eq!(default_params.view_matrix(), view.to_script());
    assert_eq!(default_params.projection_matrix(), proj.to_script());
    assert_eq!(default_params.culling_mask(), RenderLayerMask::ALL);
    assert_eq!(default_params.kind(), None);
    assert_eq!(default_params.camera_entity(), None);

    let custom = default_params
        .with_culling_mask(RenderLayerMask::new(0b101))
        .with_kind(CameraSourceKind::Camera3D)
        .with_camera_entity(cam);
    assert_eq!(custom.culling_mask(), RenderLayerMask::new(0b101));
    assert_eq!(custom.kind(), Some(CameraSourceKind::Camera3D));
    assert_eq!(custom.camera_entity(), Some(cam));
}

#[test]
fn culling_results_deduplicates_sorts_and_queries_visibility() {
    let view = Mat4::IDENTITY;
    let proj = Mat4::IDENTITY;
    let params = CullingParams::new(view.to_script(), proj.to_script()).with_culling_mask(RenderLayerMask::new(0b1100));
    let e1 = Entity::new(10, 1);
    let e2 = Entity::new(3, 2);
    let e3 = Entity::new(10, 1);
    let unseen = Entity::new(99, 1);

    let results = culling_results_from_visible(vec![e1, e2, e3], &params);
    assert_eq!(results.visible_count(), 2);
    assert_eq!(results.visible_entities(), &[e2, e1]);
    assert!(results.is_visible(e1));
    assert!(results.is_visible(e2));
    assert!(!results.is_visible(unseen));
    assert!(culling_results_contains_index(&results, 10));
    assert!(culling_results_contains_index(&results, 3));
    assert!(!culling_results_contains_index(&results, 99));
    assert_eq!(results.culling_mask(), RenderLayerMask::new(0b1100));
    assert_eq!(results.view_matrix(), view.to_script());
    assert_eq!(results.projection_matrix(), proj.to_script());
}

#[test]
fn camera_renderers_runs_registered_kind_cullers_and_rejects_non_finite_matrices() {
    fn cull_3d(_: &World, params: &CullingParams) -> Vec<Entity> {
        if params.culling_mask().value() & 1 != 0 {
            vec![Entity::new(30, 1)]
        } else {
            Vec::new()
        }
    }

    fn cull_2d(_: &World, params: &CullingParams) -> Vec<Entity> {
        if params.culling_mask().value() & 2 != 0 {
            vec![Entity::new(20, 1)]
        } else {
            Vec::new()
        }
    }

    let world = World::new();
    let mut renderers = CameraRenderers::default();
    renderers.register_kind_culler(CameraSourceKind::Camera3D, cull_3d);
    renderers.register_kind_culler(CameraSourceKind::Camera2D, cull_2d);

    let all = renderers.cull(&world, &CullingParams::new(Matrix4x4::IDENTITY, Matrix4x4::IDENTITY));
    assert_eq!(all.visible_entities(), &[Entity::new(20, 1), Entity::new(30, 1)]);

    let only_3d = renderers.cull(
        &world,
        &CullingParams::new(Matrix4x4::IDENTITY, Matrix4x4::IDENTITY).with_kind(CameraSourceKind::Camera3D),
    );
    assert_eq!(only_3d.visible_entities(), &[Entity::new(30, 1)]);

    let only_layer_2 = renderers.cull(
        &world,
        &CullingParams::new(Matrix4x4::IDENTITY, Matrix4x4::IDENTITY).with_culling_mask(RenderLayerMask::new(2)),
    );
    assert_eq!(only_layer_2.visible_entities(), &[Entity::new(20, 1)]);

    let bad = renderers.cull(
        &world,
        &CullingParams::new(Mat4::from_scale(Vec3::NAN).to_script(), Matrix4x4::IDENTITY),
    );
    assert_eq!(bad.visible_count(), 0);
}

#[test]
fn renderer_list_desc_stores_culling_results() {
    let params =
        CullingParams::new(Matrix4x4::IDENTITY, Matrix4x4::IDENTITY).with_culling_mask(RenderLayerMask::new(0xF));
    let results = culling_results_from_visible(vec![Entity::new(4, 1)], &params);
    let desc =
        crate::RendererListDesc::new(crate::material::MaterialPassTag::OPAQUE).with_culling_results(results.clone());
    assert_eq!(desc.culling_results(), Some(&results));
}
