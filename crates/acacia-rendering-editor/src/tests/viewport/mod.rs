use super::*;
use acacia_core::AssetId;
#[cfg(test)]
use acacia_core::engine::ToGlam;
#[cfg(feature = "rendering2d-test-support")]
use acacia_ecs::WorldTransform2D;
use acacia_editor_test_support::world_view::{at, node_3d};
#[cfg(any(test, feature = "rendering2d-test-support"))]
use acacia_editor_test_support::world_view::{node_2d, test_world};
#[cfg(feature = "rendering3d-test-support")]
use acacia_light3d::PointLight3D;
#[cfg(any(feature = "rendering2d-test-support", feature = "rendering3d-test-support"))]
use acacia_loader::Handle;
#[cfg(all(feature = "rendering2d-test-support", feature = "rendering3d-test-support"))]
use acacia_material::{MaterialStore, UnlitMaterial};
#[cfg(feature = "rendering3d-test-support")]
use acacia_mesh::{Mesh, cube_mesh, encode_mesh};
use acacia_node::{NodeData, NodeFile, NodeHeader};
#[cfg(all(feature = "rendering2d-test-support", feature = "rendering3d-test-support"))]
use acacia_render3d::components::MaterialId;
#[cfg(feature = "rendering3d-test-support")]
use acacia_render3d::components::MeshRenderer;
#[cfg(any(test, feature = "rendering2d-test-support"))]
use glam::Vec2;
use glam::{Quat, Vec3};
use uuid::Uuid;

/// Whether `entity`'s mesh renderer is drawn: present, enabled and on an
/// active entity.
#[cfg(feature = "rendering3d-test-support")]
pub fn draws_mesh(r: &ViewportRenderer, entity: Entity) -> bool {
    r.app
        .world
        .query_one::<&MeshRenderer, acacia_ecs::Active, ()>(entity)
        .is_some()
}

pub mod asset_hydration;
#[cfg(feature = "rendering3d-test-support")]
pub mod authoring_overlay;
#[cfg(test)]
mod box_select;
#[cfg(feature = "rendering2d-test-support")]
pub mod canvas_picking;
pub mod capture;
pub mod display_and_camera;
#[cfg(test)]
mod extension_context;
pub mod first_frame;
pub mod gizmo;
#[cfg(all(test, feature = "rendering3d-test-support"))]
mod gizmo_icons;
pub mod import_catalog;
pub mod moves;
pub mod navigation_and_guides;
#[cfg(feature = "navigation3d-test-support")]
pub mod navigation_overlay_tests;
#[cfg(test)]
mod orientation;
#[cfg(all(test, feature = "rendering3d-test-support"))]
mod palette;
pub mod preview_markers;
#[cfg(test)]
mod reload_preservation;
#[cfg(test)]
pub mod runtime_transforms;
#[cfg(feature = "rendering2d-test-support")]
pub mod runtime_ui;
#[cfg(feature = "environment3d-test-support")]
pub mod scene_sky;
#[cfg(feature = "rendering2d-test-support")]
pub mod scene_view2d;
pub mod scene_view_picking;
#[cfg(test)]
mod selection_outline;
#[cfg(feature = "rendering2d-test-support")]
pub mod sprite_picking;
#[cfg(feature = "terrain2d-test-support")]
pub mod terrain2d;
#[cfg(feature = "terrain2d-test-support")]
pub mod terrain2d_picking;
pub mod texture_presentation;
#[cfg(feature = "tilemap-test-support")]
pub mod tile_picking;
#[cfg(feature = "tilemap3d-test-support")]
pub mod tilemap3d;
pub mod tool_drawing;
#[cfg(feature = "ui-test-support")]
mod ui_debug;

#[cfg(feature = "rendering2d-test-support")]
use acacia_editor_test_support::rendering2d_fixtures::loaded_sprite_2d;

#[path = "world_loading/canonical_fragment_tests/mod.rs"]
pub mod canonical_fragment_tests;

#[cfg(feature = "tilemap-test-support")]
use acacia_editor_test_support::rendering2d_fixtures::loaded_tileset_2d;

/// A point light's one test handle: its range, `range` along +X from the
/// light, dragged along that axis between 0.5 and 50.
#[cfg(all(test, feature = "rendering3d-test-support"))]
fn point_light_range_handle(
    world: &acacia_ecs::World,
    entity: Entity,
) -> Option<acacia_editor_host::world_view::light_handles::LightHandle> {
    use acacia_editor_host::world_view::light_handles::{LightDrag, LightHandle};
    let position = world.get_component::<acacia_ecs::WorldTransform3D>(entity)?.position();
    let range = world.get_component::<PointLight3D>(entity)?.range();
    Some(LightHandle {
        component: "PointLight3D",
        field: "range",
        value: range,
        min: 0.5,
        max: 50.0,
        at: position.to_glam() + Vec3::X * range,
        drag: LightDrag::Reach {
            origin: position.to_glam(),
            axis: Vec3::X,
        },
        write: |world, entity, value| {
            if let Some(mut light) = world.get_component_mut::<PointLight3D>(entity) {
                light
                    .set_range(value)
                    .expect("the handle's range is one the light takes");
            }
        },
    })
}

/// Draw the 3D world through a test view whose meshes have `mesh_bounds`.
/// Returns the selection the view last drew its guides with.
#[cfg(test)]
pub(super) fn install_test_view_3d(
    renderer: &mut ViewportRenderer,
    mesh_bounds: Option<(Vec3, Vec3)>,
    removed_meshes: usize,
) -> std::rc::Rc<std::cell::RefCell<Vec<Entity>>> {
    install_test_view_3d_with_hydrated_materials(renderer, mesh_bounds, removed_meshes, 0)
}

#[cfg(test)]
pub(super) fn install_test_view_3d_with_hydrated_materials(
    renderer: &mut ViewportRenderer,
    mesh_bounds: Option<(Vec3, Vec3)>,
    removed_meshes: usize,
    hydrated_materials: usize,
) -> std::rc::Rc<std::cell::RefCell<Vec<Entity>>> {
    use acacia_editor_host::world_view::extensions::{WorldViewGuidePainter, WorldViewImportStore};
    use acacia_editor_host::world_view::view3d::{EditorFrame3d, ViewPose, WorldView3d};
    use glam::Mat4;
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::rc::Rc;

    struct TestView3d {
        mesh_bounds: Option<(Vec3, Vec3)>,
        removed_meshes: usize,
        hydrated_materials: usize,
        guided: Rc<RefCell<Vec<Entity>>>,
    }

    impl WorldView3d for TestView3d {
        fn aim(&self, _world: &mut acacia_ecs::World, _pose: ViewPose) {}
        fn view_projection(&self, pose: ViewPose) -> Mat4 {
            match pose {
                ViewPose::Perspective {
                    transform,
                    fov_y,
                    aspect,
                    near,
                    far,
                } => {
                    let forward = transform.rotation().to_glam() * Vec3::Z;
                    let up = transform.rotation().to_glam() * Vec3::Y;
                    let view = glam::camera::rh::view::look_at_mat4(
                        transform.position().to_glam(),
                        transform.position().to_glam() + forward,
                        up,
                    );
                    glam::camera::rh::proj::directx::perspective(fov_y, aspect, near, far) * view
                }
                ViewPose::Flat(_) => Mat4::IDENTITY,
            }
        }
        fn fov_y(&self, _world: &acacia_ecs::World) -> Option<f32> {
            None
        }
        fn draw_editor(&self, _world: &mut acacia_ecs::World, _frame: EditorFrame3d) {}
        fn draw_runtime(&self, _world: &mut acacia_ecs::World) {}
        fn pick_ray(&self, _world: &acacia_ecs::World, _origin: Vec3, _direction: Vec3) -> Option<(f32, Entity)> {
            None
        }
        fn mesh_bounds(&self, _world: &acacia_ecs::World, _entity: Entity) -> Option<(Vec3, Vec3)> {
            self.mesh_bounds
        }
        fn mesh_triangles(&self, _world: &acacia_ecs::World, _entity: Entity) -> Vec<[Vec3; 3]> {
            let Some((min, max)) = self.mesh_bounds else {
                return Vec::new();
            };
            let corner = |index: usize| {
                Vec3::new(
                    if index & 1 == 0 { min.x } else { max.x },
                    if index & 2 == 0 { min.y } else { max.y },
                    if index & 4 == 0 { min.z } else { max.z },
                )
            };
            [
                [0, 1, 3, 2],
                [4, 6, 7, 5],
                [0, 4, 5, 1],
                [2, 3, 7, 6],
                [0, 2, 6, 4],
                [1, 5, 7, 3],
            ]
            .into_iter()
            .flat_map(|[a, b, c, d]| [[corner(a), corner(b), corner(c)], [corner(a), corner(c), corner(d)]])
            .collect()
        }
        fn draws_entity(&self, _world: &acacia_ecs::World, _entity: Entity) -> bool {
            self.mesh_bounds.is_some()
        }
        fn active_camera(&self, _world: &acacia_ecs::World) -> Option<Entity> {
            None
        }
        fn camera_viewport(&self, _world: &acacia_ecs::World, _entity: Entity, _size: [u32; 2]) -> Option<[u32; 4]> {
            None
        }
        fn runtime_camera_status(&self, _world: &acacia_ecs::World, _size: [u32; 2], _output: &str) -> Option<String> {
            None
        }
        fn runtime_camera_count(&self, _world: &acacia_ecs::World) -> usize {
            0
        }
        fn sync_camera_effects(&mut self, _world: &mut acacia_ecs::World, _follow: bool) -> bool {
            false
        }
        fn spawn_preview_markers(
            &self,
            _world: &mut acacia_ecs::World,
            _markers: &acacia_editor::package::PreviewMarkers,
        ) -> Vec<Entity> {
            Vec::new()
        }
        fn decode_mesh(
            &self,
            _bytes: &[u8],
            _id: AssetId,
        ) -> Result<(Vec<Vec3>, Vec<u32>), acacia_editor_host::world_view::WorldViewError> {
            Err(acacia_editor_host::world_view::WorldViewError::renderer(
                std::io::Error::other("this view decodes no meshes"),
            ))
        }
        fn clear_hydrated_materials(&self, _world: &mut acacia_ecs::World) {}
        fn hydrate_meshes(
            &self,
            _world: &mut acacia_ecs::World,
            _store: &WorldViewImportStore,
            _error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
        ) {
        }
        fn hydrate_materials(
            &self,
            _world: &mut acacia_ecs::World,
            _store: &WorldViewImportStore,
            _removed: &HashSet<AssetId>,
            _error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
        ) -> usize {
            self.hydrated_materials
        }
        fn mesh_lod_ids(&self, _world: &acacia_ecs::World, _meshes: &HashSet<AssetId>) -> HashSet<AssetId> {
            HashSet::new()
        }
        fn rehydrate_meshes(
            &self,
            _world: &mut acacia_ecs::World,
            _store: &WorldViewImportStore,
            _changed: &HashSet<AssetId>,
            _error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
        ) -> usize {
            0
        }
        fn remove_meshes(&self, _world: &mut acacia_ecs::World, _removed: &HashSet<AssetId>) -> usize {
            self.removed_meshes
        }
        fn draw_guides(
            &self,
            _world: &acacia_ecs::World,
            selection: &[Entity],
            _view_projection: Mat4,
            _palette: &acacia_editor_theme::viewport::ViewportPalette,
            _painter: &mut dyn WorldViewGuidePainter,
        ) {
            selection.clone_into(&mut self.guided.borrow_mut());
        }
        fn light_handles(
            &self,
            _world: &acacia_ecs::World,
            _entity: Entity,
            _view_projection: Mat4,
        ) -> Vec<acacia_editor_host::world_view::light_handles::LightHandle> {
            #[cfg(feature = "rendering3d-test-support")]
            return point_light_range_handle(_world, _entity).into_iter().collect();
            #[cfg(not(feature = "rendering3d-test-support"))]
            Vec::new()
        }
    }

    let guided = Rc::default();
    renderer.view_3d = Some(Box::new(TestView3d {
        mesh_bounds,
        removed_meshes,
        hydrated_materials,
        guided: Rc::clone(&guided),
    }));
    guided
}
