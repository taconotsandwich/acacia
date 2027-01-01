//! The editor's 3D view: the editor camera's `Camera3D`, the overlays it
//! draws, and the meshes, cameras and lights of the authored world it reads.

use acacia_core::engine::ToGlam;
use std::cell::RefCell;
use std::collections::HashSet;

use acacia_core::{AssetId, Entity};
use acacia_ecs::{IncludeInactive, World, WorldTransform3D};
use acacia_editor::package::PreviewMarkers;
use acacia_editor_host::world_view::extensions::{WorldViewGuidePainter, WorldViewImportStore};
use acacia_editor_host::world_view::light_handles::LightHandle;
use acacia_editor_host::world_view::view3d::{EditorFrame3d, ViewPose, WorldView3d, WorldView3dProvider};
use acacia_editor_protocol::viewport::{GizmoIconComponent, GizmoKind};
use acacia_editor_theme::viewport::ViewportPalette;
use acacia_loader::{AssetLoader, LoadContext};
use acacia_post::CameraEffectAvailability;
use acacia_render::CameraClearMode;
use acacia_render3d::components::{MeshFilter, MeshRenderer};
use acacia_render3d::{Camera3D, ExclusiveCamera3D, ExposureSettings, ProjectionType, Skybox};
use glam::{Mat4, Vec3};

use super::camera_effects::FollowedCameraEffects;
use super::guides::GuideView;
use super::{EditorOverlays3D, camera, camera_effects, grid, guides, picking, preview_markers, runtime_camera};

struct Editor3dView {
    camera: Entity,
    overlays: EditorOverlays3D,
    followed: Option<FollowedCameraEffects>,
}

fn create(app: &mut acacia_app::App, camera: Entity, pose: ViewPose, clear_color: [f32; 4]) -> Box<dyn WorldView3d> {
    // RenderPlugin3D registers Camera3D; the registration is idempotent.
    app.world.register_component::<Camera3D>("Camera3D");
    app.world
        .register_component::<acacia_render::CameraRenderOverrides>("CameraRenderOverrides");
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(clear_color)
            // Outrank any camera authored in the world so the editor view wins.
            .with_priority(1000),
    );
    let overlays = EditorOverlays3D {
        grid: grid::spawn_editor_grid(app),
    };
    app.world.insert_resource(overlays);
    app.world
        .insert_resource(CameraEffectAvailability { camera, enabled: false });
    let view = Editor3dView {
        camera,
        overlays,
        followed: None,
    };
    view.aim(&mut app.world, pose);
    Box::new(view)
}

impl Editor3dView {
    /// Show or hide the grid overlay.
    fn show_overlays(&self, world: &mut World, grid: bool) {
        world.set_component_enabled::<MeshRenderer>(self.overlays.grid, grid);
    }
}

/// The 2D view of a project whose player tone-maps its 2D layer renders as
/// that player's `Camera2D` does, without a photometric exposure, so the
/// tone map returns the colours the layer draws.
fn editor_exposure(frame: EditorFrame3d) -> ExposureSettings {
    if frame.view_2d_active && frame.tone_mapped_2d {
        // 2^compensation / (1.2 * 2^ev100) = 1.
        ExposureSettings {
            mode: Some(acacia_render::camera::ExposureMode::Fixed),
            ev100: 0.0,
            compensation: 1.2_f32.log2(),
            ..ExposureSettings::default()
        }
    } else {
        ExposureSettings::default()
    }
}

/// The 3D view draws the sky the scene authors behind it, as the player's
/// cameras do; the 2D view and a scene with no sky keep the editor clear.
/// The skybox loader builds the sky during the tick, so this follows the
/// sky the last tick built.
fn editor_clear_mode(world: &World, frame: EditorFrame3d) -> CameraClearMode {
    let sky = world.get_resource::<Skybox>().is_some_and(|skybox| skybox.enabled);
    if sky && !frame.view_2d_active {
        CameraClearMode::Sky
    } else {
        CameraClearMode::SolidColor
    }
}

impl WorldView3d for Editor3dView {
    fn aim(&self, world: &mut World, pose: ViewPose) {
        let (transform, projection, framing) = camera::camera_of(pose);
        if let Some(mut camera) = world.get_component_mut::<Camera3D>(self.camera) {
            camera.set_projection_type(projection);
            let lens = camera::with_framing(camera.lens(), framing);
            camera.set_lens(lens);
        }
        if let Some(mut global) = world.get_component_mut::<WorldTransform3D>(self.camera) {
            *global = transform;
        }
    }

    fn view_projection(&self, pose: ViewPose) -> Mat4 {
        let (transform, projection, framing) = camera::camera_of(pose);
        camera::view_projection(&transform, projection, framing)
    }

    fn fov_y(&self, world: &World) -> Option<f32> {
        let camera = world.get_component::<Camera3D>(self.camera)?;
        match camera.projection_type() {
            ProjectionType::Perspective { .. } => Some(camera.lens().field_of_view),
            ProjectionType::Orthographic { .. } => None,
        }
    }

    fn draw_editor(&self, world: &mut World, frame: EditorFrame3d) {
        // Render from the editor camera alone: the authored runtime cameras
        // keep their enable state for the Game View.
        let clear_mode = editor_clear_mode(world, frame);
        world.insert_resource(ExclusiveCamera3D(self.camera));
        world.set_component_enabled::<Camera3D>(self.camera, !frame.direct);
        if let Some(mut camera) = world.get_component_mut::<Camera3D>(self.camera) {
            camera.set_clear_mode(clear_mode);
            camera.set_clear_color(frame.clear_color);
            camera.set_exposure(editor_exposure(frame));
        }
        self.show_overlays(world, !frame.view_2d_active);
    }

    fn draw_runtime(&self, world: &mut World) {
        world.remove_resource::<ExclusiveCamera3D>();
        world.set_component_enabled::<Camera3D>(self.camera, false);
        self.show_overlays(world, false);
    }

    fn pick_ray(&self, world: &World, origin: Vec3, direction: Vec3) -> Option<(f32, Entity)> {
        picking::nearest_mesh(world, &self.overlays, origin, direction)
    }

    fn mesh_bounds(&self, world: &World, entity: Entity) -> Option<(Vec3, Vec3)> {
        let filter = world.get_component::<MeshFilter>(entity)?;
        let runtime_meshes = world.get_resource::<acacia_render3d::RuntimeMeshRegistry>();
        let mesh = acacia_render3d::engine::mesh_filter_resolve_mesh(&filter, runtime_meshes.as_deref())?;
        let bounds = mesh.bounds();
        Some((bounds.min().to_glam(), bounds.max().to_glam()))
    }

    fn mesh_triangles(&self, world: &World, entity: Entity) -> Vec<[Vec3; 3]> {
        let runtime_meshes = world.get_resource::<acacia_render3d::RuntimeMeshRegistry>();
        let Some(mesh) = world
            .get_component::<MeshFilter>(entity)
            .and_then(|filter| acacia_render3d::engine::mesh_filter_resolve_mesh(&filter, runtime_meshes.as_deref()))
        else {
            return Vec::new();
        };
        picking::mesh_triangles(
            acacia_mesh::engine::positions(&mesh),
            acacia_mesh::engine::indices(&mesh),
        )
    }

    fn draws_entity(&self, world: &World, entity: Entity) -> bool {
        world.get_component::<MeshFilter>(entity).is_some() || world.get_component::<Camera3D>(entity).is_some()
    }

    fn active_camera(&self, world: &World) -> Option<Entity> {
        runtime_camera::active(world, self.camera).map(|(entity, _)| entity)
    }

    fn camera_viewport(&self, world: &World, entity: Entity, size: [u32; 2]) -> Option<[u32; 4]> {
        runtime_camera::viewport(world, entity, size)
    }

    fn runtime_camera_status(&self, world: &World, size: [u32; 2], output: &str) -> Option<String> {
        runtime_camera::status(world, self.camera, size, output)
    }

    fn runtime_camera_count(&self, world: &World) -> usize {
        runtime_camera::count(world, self.camera)
    }

    fn sync_camera_effects(&mut self, world: &mut World, follow: bool) -> bool {
        camera_effects::sync(world, self.camera, &mut self.followed, follow)
    }

    fn spawn_preview_markers(&self, world: &mut World, markers: &PreviewMarkers) -> Vec<Entity> {
        preview_markers::spawn(world, markers)
    }

    fn decode_mesh(
        &self,
        bytes: &[u8],
        id: AssetId,
    ) -> Result<(Vec<Vec3>, Vec<u32>), acacia_editor_host::world_view::WorldViewError> {
        let mesh = acacia_mesh::MeshLoader
            .load(bytes, &mut LoadContext::new(id))
            .map_err(acacia_editor_host::world_view::WorldViewError::renderer)?;
        let data = acacia_mesh::engine::mesh_into_data(mesh);
        Ok((data.positions.into_iter().map(Vec3::from).collect(), data.indices))
    }

    fn clear_hydrated_materials(&self, world: &mut World) {
        acacia_world_hydrate::clear_direct_hydrated_material_assets(world);
    }

    fn hydrate_meshes(
        &self,
        world: &mut World,
        store: &WorldViewImportStore,
        error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
    ) {
        acacia_world_hydrate::hydrate_mesh_assets(world, &store.artifacts(error, &HashSet::new()));
    }

    fn hydrate_materials(
        &self,
        world: &mut World,
        store: &WorldViewImportStore,
        removed: &HashSet<AssetId>,
        error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
    ) -> usize {
        let artifacts = store.artifacts(error, removed);
        acacia_world_hydrate::hydrate_material_assets(world, &artifacts, &artifacts)
    }

    fn mesh_lod_ids(&self, world: &World, meshes: &HashSet<AssetId>) -> HashSet<AssetId> {
        let mut lods = HashSet::new();
        world.for_each_instance::<MeshFilter>(IncludeInactive, |_, filter| {
            if meshes.contains(&acacia_render3d::engine::mesh_filter_handle(filter).id()) {
                lods.extend(
                    acacia_render3d::engine::mesh_filter_lod_meshes(filter)
                        .iter()
                        .map(|handle| handle.id()),
                );
            }
        });
        lods
    }

    fn rehydrate_meshes(
        &self,
        world: &mut World,
        store: &WorldViewImportStore,
        changed: &HashSet<AssetId>,
        error: &RefCell<Option<acacia_asset::AssetRegistryError>>,
    ) -> usize {
        acacia_world_hydrate::rehydrate_mesh_assets(world, changed, &store.artifacts(error, &HashSet::new()))
    }

    fn remove_meshes(&self, world: &mut World, removed: &HashSet<AssetId>) -> usize {
        acacia_world_hydrate::remove_mesh_assets(world, removed)
    }

    fn draw_guides(
        &self,
        world: &World,
        selection: &[Entity],
        view_projection: Mat4,
        palette: &ViewportPalette,
        painter: &mut dyn WorldViewGuidePainter,
    ) {
        guides::draw(
            &GuideView {
                world,
                editor_camera: self.camera,
                selection,
                view_proj: view_projection,
                palette,
            },
            painter,
        );
    }

    fn light_handles(&self, world: &World, entity: Entity, view_projection: Mat4) -> Vec<LightHandle> {
        guides::lights::handles(world, entity, view_projection)
    }
}

const EDITOR_3D_VIEW: WorldView3dProvider = WorldView3dProvider {
    package: "acacia-rendering3d",
    create,
};

/// The components whose nodes the scene view marks with an icon: the lights
/// and the cameras.
const ICON_COMPONENTS: [GizmoIconComponent; 6] = [
    light_icon("acacia.render3d.PointLight3D"),
    light_icon("acacia.render3d.SpotLight3D"),
    light_icon("acacia.render3d.DirectionalLight3D"),
    light_icon("acacia.render3d.RectLight"),
    light_icon("acacia.render3d.DiscLight"),
    GizmoIconComponent {
        component: "acacia.render3d.Camera3D",
        kind: GizmoKind::Camera,
    },
];

const fn light_icon(component: &'static str) -> GizmoIconComponent {
    GizmoIconComponent {
        component,
        kind: GizmoKind::Light,
    }
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(EDITOR_3D_VIEW);
    for icon in ICON_COMPONENTS {
        registry.add(icon);
    }
}

#[cfg(test)]
#[path = "../tests/world_view/view.rs"]
mod tests;
