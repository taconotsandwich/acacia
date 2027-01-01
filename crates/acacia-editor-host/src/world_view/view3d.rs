//! The 3D view of the World View: what the view asks of the package that
//! renders 3D worlds. The view keeps the editor camera's entity and pose;
//! the package keeps the camera's renderer state, the overlays it draws and
//! the 3D components it reads. No package registered means no 3D drawn.

use acacia_core::Rect;
use std::cell::RefCell;
use std::collections::HashSet;

use acacia_core::{AssetId, Color, Entity};
use acacia_ecs::{World, WorldTransform3D};
use acacia_editor::package::PreviewMarkers;
use acacia_editor_theme::viewport::ViewportPalette;
use glam::{Mat4, Vec3};

use super::extensions::{WorldViewGuidePainter, WorldViewImportStore};
use super::light_handles::LightHandle;

/// Where the editor camera looks from, and how it projects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewPose {
    Perspective {
        transform: WorldTransform3D,
        fov_y: f32,
        aspect: f32,
        near: f32,
        far: f32,
    },
    /// Looking straight down -Z at the z = 0 plane over this rectangle.
    Flat(Rect),
}

/// What the view decided for the editor camera's frame.
#[derive(Clone, Copy, Debug)]
pub struct EditorFrame3d {
    /// The color behind the world, in sRGB.
    pub clear_color: Color,
    /// Whether the editor's 2D view is active over the 3D world.
    pub view_2d_active: bool,
    /// Whether the 2D view draws tone mapped.
    pub tone_mapped_2d: bool,
    /// Whether the frame draws straight to the surface, without the camera.
    pub direct: bool,
}

/// The 3D side of one World View surface. `size` is the view's size in
/// pixels.
pub trait WorldView3d {
    /// Point the editor camera along `pose`.
    fn aim(&self, world: &mut World, pose: ViewPose);
    fn view_projection(&self, pose: ViewPose) -> Mat4;
    /// The vertical field of view of the editor camera, when it has one.
    fn fov_y(&self, world: &World) -> Option<f32>;
    /// Draw the authored world from the editor camera.
    fn draw_editor(&self, world: &mut World, frame: EditorFrame3d);
    /// Draw the authored world from its own cameras.
    fn draw_runtime(&self, world: &mut World);
    /// The nearest drawn mesh a world ray hits, and its distance.
    fn pick_ray(&self, world: &World, origin: Vec3, direction: Vec3) -> Option<(f32, Entity)>;
    /// The local bounds of an entity's loaded mesh.
    fn mesh_bounds(&self, world: &World, entity: Entity) -> Option<(Vec3, Vec3)>;
    /// The triangles of an entity's loaded mesh, in its local space; none
    /// when it has no loaded mesh.
    fn mesh_triangles(&self, world: &World, entity: Entity) -> Vec<[Vec3; 3]>;
    /// Whether an entity has something the package draws in 3D.
    fn draws_entity(&self, world: &World, entity: Entity) -> bool;
    /// The runtime camera that draws the authored world, if one does.
    fn active_camera(&self, world: &World) -> Option<Entity>;
    /// The pixel rectangle a camera draws into.
    fn camera_viewport(&self, world: &World, entity: Entity, size: [u32; 2]) -> Option<[u32; 4]>;
    fn runtime_camera_status(&self, world: &World, size: [u32; 2], output: &str) -> Option<String>;
    /// The authored cameras, without the editor camera.
    fn runtime_camera_count(&self, world: &World) -> usize;
    /// Copy the active camera's lens and effects onto the editor camera, or
    /// drop them; whether anything changed.
    fn sync_camera_effects(&mut self, world: &mut World, follow: bool) -> bool;
    fn spawn_preview_markers(&self, world: &mut World, markers: &PreviewMarkers) -> Vec<Entity>;
    /// Positions and triangle indices of a mesh asset, or why its bytes do
    /// not decode.
    fn decode_mesh(&self, bytes: &[u8], id: AssetId) -> Result<(Vec<Vec3>, Vec<u32>), super::WorldViewError>;
    fn clear_hydrated_materials(&self, world: &mut World);
    fn hydrate_meshes(
        &self,
        world: &mut World,
        store: &WorldViewImportStore,
        error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
    );
    /// Hydrate the world's materials, reading none of `removed`.
    fn hydrate_materials(
        &self,
        world: &mut World,
        store: &WorldViewImportStore,
        removed: &HashSet<AssetId>,
        error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
    ) -> usize;
    /// The level-of-detail meshes of the drawn meshes in `meshes`.
    fn mesh_lod_ids(&self, world: &World, meshes: &HashSet<AssetId>) -> HashSet<AssetId>;
    fn rehydrate_meshes(
        &self,
        world: &mut World,
        store: &WorldViewImportStore,
        changed: &HashSet<AssetId>,
        error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
    ) -> usize;
    fn remove_meshes(&self, world: &mut World, removed: &HashSet<AssetId>) -> usize;
    /// Draw the 3D authoring guides in the colors of `palette`: camera
    /// frustums, then lights and baked lighting. `selection` holds the
    /// selected entities in selection order, the active one last: every
    /// selected guide takes the accent, and the lightmap texel density shows
    /// on the active one. Cameras and lights draw only while the painter
    /// shows their [`GizmoKind`].
    ///
    /// [`GizmoKind`]: acacia_editor_protocol::viewport::GizmoKind
    fn draw_guides(
        &self,
        world: &World,
        selection: &[Entity],
        view_projection: Mat4,
        palette: &ViewportPalette,
        painter: &mut dyn WorldViewGuidePainter,
    );
    /// The handles of the light on `entity`, placed for the view drawing with
    /// `view_projection`; none when it holds no light with handles.
    fn light_handles(&self, world: &World, entity: Entity, view_projection: Mat4) -> Vec<LightHandle>;
}

/// A package that renders 3D worlds. `create` takes the editor camera's
/// entity, its first pose and the editor's clear color, in sRGB.
pub struct WorldView3dProvider {
    pub package: &'static str,
    pub create: fn(&mut acacia_app::App, Entity, ViewPose, Color) -> Box<dyn WorldView3d>,
}
