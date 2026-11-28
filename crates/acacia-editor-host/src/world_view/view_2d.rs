//! The 2D view of the World View: the editor camera a 2D renderer package
//! drives over the z = 0 plane, and what the view asks of that package.

use acacia_core::Entity;
use acacia_ecs::World;
use glam::{Vec2, Vec3};

/// The world rectangle a 2D view shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewBounds {
    pub min: Vec2,
    pub max: Vec2,
}

impl ViewBounds {
    pub fn new(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }
}

/// The editor's 2D camera, kept by the package that renders 2D. `size` is
/// the view's size in pixels.
pub trait WorldView2d {
    /// The entity of the editor's 2D camera.
    fn camera(&self) -> Entity;
    /// Whether the editor's 2D camera draws.
    fn active(&self, world: &World) -> bool;
    /// Enable the editor's 2D camera over the world it keeps.
    fn configure(&mut self, world: &mut World, size: [u32; 2]);
    fn disable(&mut self, world: &mut World);
    /// The world rectangle the enabled camera shows.
    fn bounds(&self, world: &World, size: [u32; 2]) -> Option<ViewBounds>;
    fn pan(&mut self, world: &World, dx: f32, dy: f32, size: [u32; 2]);
    /// Scale the world height the camera shows by `factor`.
    fn zoom(&mut self, world: &World, factor: f32, size: [u32; 2]);
    fn fly(&mut self, world: &World, direction: Vec3, dt: f32, size: [u32; 2]);
    /// Centre the camera on `center`, showing `height` world units when
    /// given.
    fn frame(&mut self, world: &World, size: [u32; 2], center: Vec2, height: Option<f32>);
    fn screen_to_world(&self, world: &World, size: [u32; 2], point: Vec2) -> Option<Vec2>;
    /// Draw only through the editor's 2D camera, or through every camera.
    fn render_alone(&self, world: &mut World, alone: bool);
    /// The clear colour of the runtime camera the view follows.
    fn runtime_background(&self, world: &World) -> Option<[f32; 4]>;
    /// Whether the 2D layer draws before the tone map.
    fn tone_mapped(&self, world: &World) -> bool;
    /// The status line of the runtime 2D camera a Game View draws through.
    fn runtime_camera_status(&self, world: &World, output: &str) -> Option<String>;
    /// The authored 2D cameras of the world.
    fn runtime_camera_count(&self, world: &World) -> usize;
    /// The runtime 2D camera a Game View draws through, and the world
    /// rectangle it shows at `size`.
    fn runtime_camera_bounds(&self, world: &World, size: [u32; 2]) -> Option<(Entity, ViewBounds)>;
    /// The world rectangle 2D camera `entity` shows at `size`.
    fn camera_bounds(&self, world: &World, entity: Entity, size: [u32; 2]) -> Option<ViewBounds>;
    /// The authored 2D cameras the view outlines, with what each shows.
    fn camera_guides(&self, world: &World, size: [u32; 2]) -> Vec<(Entity, ViewBounds)>;
    /// Draw a 2D project as its player composes it, when `enabled`; whether
    /// it does.
    fn select_composition(&self, world: &mut World, enabled: bool) -> bool;
    /// Whether the world holds 2D content the view should open on.
    fn has_surface(&self, world: &World) -> bool;
    fn position(&self) -> Vec2;
    fn world_height(&self) -> Option<f32>;
}

/// The package that keeps the editor's 2D camera. `create` spawns it,
/// disabled, clearing to `clear_color`.
pub struct WorldView2dProvider {
    pub package: &'static str,
    pub create: fn(&mut acacia_app::App, [f32; 4]) -> Box<dyn WorldView2d>,
}

#[linkme::distributed_slice]
pub static WORLD_VIEW_2D: [WorldView2dProvider];
