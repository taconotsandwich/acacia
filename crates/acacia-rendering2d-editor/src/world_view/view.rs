//! The editor's 2D camera: the World View's 2D view over the z = 0 plane,
//! seeded from the camera a player would draw through.

use acacia_core::engine::ToGlam;
use acacia_core::{Color, Entity, Rect, Resource, Vector2};
use acacia_ecs::{Active, IncludeInactive, Transform2D, World, WorldTransform2D};
use acacia_editor_host::world_view::view2d::{WorldView2d, WorldView2dProvider};
use acacia_editor_protocol::viewport::{GizmoIconComponent, GizmoKind};
use acacia_node::NodeComponent;
use acacia_render::ScreenSize;
use acacia_render2d::{
    Camera2D, ExclusiveCamera2D, PixelScalingMode, PixelSnapMode, PixelsPerUnit, Render2DSettings, SpriteRenderer,
};
use glam::{Vec2, Vec3};

/// The zoom the editor's 2D camera shows a world with no 2D camera at.
const FALLBACK_ZOOM: f32 = 1.0;

/// Identifies the editor's own hidden 2D camera entity in the World View world
/// so 2D guide extensions ignore it.
pub(super) struct Editor2dCameraEntity(pub(super) Entity);
impl Resource for Editor2dCameraEntity {}

struct Editor2dView {
    camera: Entity,
    position: Vec2,
    world_height: Option<f32>,
    clear_color: Color,
}

fn screen(size: [u32; 2]) -> ScreenSize {
    ScreenSize::new(size[0], size[1])
}

pub(super) fn pixels_per_unit(world: &World) -> PixelsPerUnit {
    world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default()
}

/// Where 2D camera `entity` stands: its world position, else its local one.
pub(super) fn camera_position(world: &World, entity: Entity) -> Vec2 {
    world
        .get_component::<WorldTransform2D>(entity)
        .map(|transform| transform.position())
        .or_else(|| {
            world
                .get_component::<Transform2D>(entity)
                .map(|transform| transform.local_position())
        })
        .unwrap_or(Vector2::ZERO)
        .to_glam()
}

/// Virtual reference resolution rectangle in world space for a non-`Free`
/// [`Camera2D`], centered on the camera's effective center. Returns `None` for
/// [`PixelScalingMode::Free`].
pub(super) fn camera_2d_virtual_reference_rect(
    camera: &Camera2D,
    position: Vec2,
    screen: &ScreenSize,
    settings: &Render2DSettings,
) -> Option<Rect> {
    if camera.scaling_mode() == PixelScalingMode::Free {
        return None;
    }
    let outer = acacia_render2d::viewport_rect(camera, position, screen, settings);
    let center = (outer.min() + outer.max()) * 0.5;
    let ppu_val = settings.ppu.value();
    let zoom = camera.zoom().abs().max(f32::EPSILON);
    let reference = camera.reference_resolution();
    let size = Vec2::new(
        reference.x.max(1) as f32 / (ppu_val * zoom),
        reference.y.max(1) as f32 / (ppu_val * zoom),
    );
    let min = center.to_glam() - size * 0.5;
    Some(acacia_core::engine::rect(min.x, min.y, size.x, size.y))
}

fn rects_approx_eq(a: Rect, b: Rect) -> bool {
    (a.min() - b.min()).abs().to_glam().max_element() <= 1e-4
        && (a.max() - b.max()).abs().to_glam().max_element() <= 1e-4
}

impl Editor2dView {
    /// The world's pixels per world unit, never zero.
    fn scale(world: &World) -> f32 {
        pixels_per_unit(world).value()
    }

    /// The world height the camera shows at `FALLBACK_ZOOM`.
    fn fallback_height(world: &World, size: [u32; 2]) -> f32 {
        size[1].max(1) as f32 / (Self::scale(world) * FALLBACK_ZOOM)
    }

    /// The 2D camera a player would draw through, ignoring the editor's own.
    fn active_runtime_camera(&self, world: &World) -> Option<(Entity, Camera2D, Vec2)> {
        let mut cameras = Vec::new();
        world.for_each_instance::<Camera2D>(Active, |entity, camera| {
            if entity != self.camera {
                cameras.push((entity, *camera, ()));
            }
        });
        let (entity, camera, ()) = acacia_render2d::select_active_camera_2d(cameras)?;
        Some((entity, camera, camera_position(world, entity)))
    }

    /// Start from what the player's 2D camera shows, the first time the view
    /// moves.
    fn seed(&mut self, world: &World, size: [u32; 2]) {
        if self.world_height.is_some() {
            return;
        }
        if let Some((_, camera, position)) = self.active_runtime_camera(world) {
            let zoom = camera.zoom().abs().max(f32::EPSILON);
            self.position = position;
            self.world_height = Some(size[1].max(1) as f32 / (Self::scale(world) * zoom));
        } else {
            self.position = Vec2::ZERO;
            self.world_height = Some(Self::fallback_height(world, size));
        }
    }
}

impl WorldView2d for Editor2dView {
    fn camera(&self) -> Entity {
        self.camera
    }

    fn active(&self, world: &World) -> bool {
        world.query_one::<&Camera2D, Active, ()>(self.camera).is_some()
    }

    fn configure(&mut self, world: &mut World, size: [u32; 2]) {
        self.seed(world, size);
        let world_height = self
            .world_height
            .unwrap_or_else(|| Self::fallback_height(world, size))
            .max(f32::EPSILON);
        let zoom = size[1].max(1) as f32 / (Self::scale(world) * world_height);
        let background = self.runtime_background(world).unwrap_or(self.clear_color);
        world.set_component_enabled::<Camera2D>(self.camera, true);
        if let Some(mut camera) = world.get_component_mut::<Camera2D>(self.camera) {
            camera.set_priority(10_000);
            // A view too large or small to have a zoom keeps the last one.
            let _ = camera.set_zoom(zoom);
            camera.set_clear_color(background);
        }
        if let Some(mut transform) = world.get_component_mut::<WorldTransform2D>(self.camera) {
            *transform = acacia_ecs::engine::world_transform_2d(self.position, 0.0, Vec2::ONE);
        }
    }

    fn disable(&mut self, world: &mut World) {
        world.set_component_enabled::<Camera2D>(self.camera, false);
    }

    fn bounds(&self, world: &World, size: [u32; 2]) -> Option<Rect> {
        let camera = world.get_component::<Camera2D>(self.camera).map(|camera| *camera)?;
        if !self.active(world) {
            return None;
        }
        let position = world
            .get_component::<WorldTransform2D>(self.camera)
            .map(|transform| transform.position())?;
        Some(acacia_render2d::viewport_rect(
            &camera,
            position.to_glam(),
            &screen(size),
            &Render2DSettings::from_world(world),
        ))
    }

    fn pan(&mut self, world: &World, dx: f32, dy: f32, size: [u32; 2]) {
        let Some(bounds) = self.bounds(world, size) else {
            return;
        };
        let world_per_pixel = bounds.height() / size[1].max(1) as f32;
        self.position.x -= dx * world_per_pixel;
        self.position.y += dy * world_per_pixel;
    }

    fn zoom(&mut self, world: &World, factor: f32, size: [u32; 2]) {
        self.seed(world, size);
        let current = self
            .world_height
            .unwrap_or_else(|| Self::fallback_height(world, size))
            .max(1.0e-4);
        self.world_height = Some((current * factor).clamp(0.01, 100_000.0));
    }

    fn fly(&mut self, world: &World, direction: Vec3, dt: f32, size: [u32; 2]) {
        if direction == Vec3::ZERO {
            return;
        }
        self.seed(world, size);
        let current_height = self.world_height.unwrap_or(10.0).max(0.01);
        let planar = Vec2::new(direction.x, -direction.z);
        if planar != Vec2::ZERO {
            self.position += planar.normalize() * current_height * dt;
        }
        if direction.y != 0.0 {
            let factor = (-direction.y * dt * 2.0).exp();
            self.world_height = Some((current_height * factor).clamp(0.01, 100_000.0));
        }
    }

    fn frame(&mut self, world: &World, size: [u32; 2], center: Vec2, height: Option<f32>) {
        self.seed(world, size);
        self.position = center;
        if let Some(height) = height {
            self.world_height = Some(height);
        }
    }

    fn screen_to_world(&self, world: &World, size: [u32; 2], point: Vec2) -> Option<Vec2> {
        let camera = world.get_component::<Camera2D>(self.camera).map(|camera| *camera)?;
        Some(acacia_render2d::screen_to_world(
            &camera,
            camera_position(world, self.camera),
            point,
            &screen(size),
            &Render2DSettings::from_world(world),
        ))
    }

    /// While `alone`, no authored `Camera2D` renders or is the active one, so
    /// the 3D view draws the sprites its camera sees in the world and the
    /// 2D view draws from the editor's own `Camera2D`.
    fn render_alone(&self, world: &mut World, alone: bool) {
        if alone {
            world.insert_resource(ExclusiveCamera2D(self.camera));
        } else {
            world.remove_resource::<ExclusiveCamera2D>();
        }
    }

    fn runtime_background(&self, world: &World) -> Option<Color> {
        self.active_runtime_camera(world)
            .map(|(_, camera, _)| camera.clear_color())
    }

    fn tone_mapped(&self, world: &World) -> bool {
        super::composition::camera2d_layer_tone_mapped(world)
    }

    fn runtime_camera_status(&self, world: &World, output: &str) -> Option<String> {
        let (_, camera, position) = self.active_runtime_camera(world)?;
        Some(format!(
            "Camera2D | pos ({:.2}, {:.2}) | priority {} | zoom {:.2} | output {output}",
            position.x,
            position.y,
            camera.priority(),
            camera.zoom()
        ))
    }

    fn runtime_camera_count(&self, world: &World) -> usize {
        // Exclude the editor's own hidden 2D navigation camera, as every other
        // census of the World View's cameras does. Without it, a pure-3D
        // scene with zero authored Camera2D nodes still reported "Camera2D 1"
        // (finding E18).
        let mut count = 0;
        world.for_each_instance::<Camera2D>(IncludeInactive, |entity, _| {
            if entity != self.camera {
                count += 1;
            }
        });
        count
    }

    fn runtime_camera_bounds(&self, world: &World, size: [u32; 2]) -> Option<(Entity, Rect)> {
        let (entity, camera, position) = self.active_runtime_camera(world)?;
        let settings = Render2DSettings::from_world(world);
        let rect = acacia_render2d::viewport_rect(&camera, position, &screen(size), &settings);
        Some((entity, rect))
    }

    fn camera_bounds(&self, world: &World, entity: Entity, size: [u32; 2]) -> Option<Rect> {
        let camera = world.get_component::<Camera2D>(entity)?;
        let position = world.get_component::<WorldTransform2D>(entity)?.position();
        Some(acacia_render2d::viewport_rect(
            &camera,
            position.to_glam(),
            &screen(size),
            &Render2DSettings::from_world(world),
        ))
    }

    fn camera_guides(&self, world: &World, size: [u32; 2]) -> Vec<(Entity, Rect)> {
        let screen = screen(size);
        let settings = Render2DSettings::from_world(world);
        let mut guides = Vec::new();
        world.for_each_instance::<Camera2D>(Active, |entity, camera| {
            if entity == self.camera {
                return;
            }
            let position = camera_position(world, entity);
            let outer_rect = acacia_render2d::viewport_rect(camera, position, &screen, &settings);
            guides.push((entity, outer_rect));
            if let Some(ref_rect) = camera_2d_virtual_reference_rect(camera, position, &screen, &settings)
                && !rects_approx_eq(outer_rect, ref_rect)
            {
                guides.push((entity, ref_rect));
            }
        });
        guides
    }

    fn select_composition(&self, world: &mut World, enabled: bool) -> bool {
        super::composition::select_project_composition(world, enabled)
    }

    fn has_surface(&self, world: &World) -> bool {
        let mut found = false;
        world.for_each_instance::<Camera2D>(IncludeInactive, |entity, _| {
            found |= entity != self.camera;
        });
        world.for_each_instance::<SpriteRenderer>(IncludeInactive, |_, _| found = true);
        found
    }

    fn pixels_per_unit(&self, world: &World) -> Option<f32> {
        Some(Self::scale(world))
    }

    fn position(&self) -> Vec2 {
        self.position
    }

    fn world_height(&self) -> Option<f32> {
        self.world_height
    }
}

/// Spawn the editor's 2D camera, disabled, clearing to `clear_color`.
fn create(app: &mut acacia_app::App, clear_color: Color) -> Box<dyn WorldView2d> {
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera2D::default()
            .with_priority(10_000)
            .with_clear_color(clear_color)
            .with_pixel_snap_mode(Some(PixelSnapMode::None)),
    );
    app.world.add_component(camera, WorldTransform2D::identity());
    app.world.set_component_enabled::<Camera2D>(camera, false);
    app.world.insert_resource(Editor2dCameraEntity(camera));
    Box::new(Editor2dView {
        camera,
        position: Vec2::ZERO,
        world_height: None,
        clear_color,
    })
}

const EDITOR_2D_VIEW: WorldView2dProvider = WorldView2dProvider {
    package: "acacia-rendering2d",
    create,
};

/// The scene view marks every `Camera2D` with the camera icon, so a camera
/// with nothing else to see can be seen and clicked.
const CAMERA_ICON: GizmoIconComponent = GizmoIconComponent {
    component: <Camera2D as NodeComponent>::DESCRIPTOR_KEY,
    kind: GizmoKind::Camera,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(EDITOR_2D_VIEW);
    registry.add(CAMERA_ICON);
}

#[cfg(test)]
#[path = "../tests/world_view/view.rs"]
mod tests;
