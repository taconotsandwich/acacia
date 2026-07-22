use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use glam::{Mat4, Quat};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CameraClearMode {
    #[default]
    Skybox,
    SolidColor,
    DepthOnly,
    DontClear,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CameraRenderType {
    #[default]
    Base,
    Overlay,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CameraViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl CameraViewport {
    pub const FULL: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    pub fn sanitized(self) -> Self {
        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.width.is_finite()
            || !self.height.is_finite()
        {
            return Self::FULL;
        }

        let x = self.x.clamp(0.0, 1.0);
        let y = self.y.clamp(0.0, 1.0);
        let width = if self.width > 0.0 { self.width } else { 1.0 };
        let height = if self.height > 0.0 { self.height } else { 1.0 };
        let width = width.min(1.0 - x);
        let height = height.min(1.0 - y);

        if width <= 0.0 || height <= 0.0 {
            return Self::FULL;
        }

        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn pixel_rect(self, target_width: u32, target_height: u32) -> CameraViewportPixels {
        let target_width = target_width.max(1);
        let target_height = target_height.max(1);
        let sanitized = self.sanitized();

        let left = (sanitized.x * target_width as f32)
            .floor()
            .clamp(0.0, target_width.saturating_sub(1) as f32) as u32;
        let top = (sanitized.y * target_height as f32)
            .floor()
            .clamp(0.0, target_height.saturating_sub(1) as f32) as u32;
        let right = ((sanitized.x + sanitized.width) * target_width as f32)
            .ceil()
            .clamp((left + 1) as f32, target_width as f32) as u32;
        let bottom = ((sanitized.y + sanitized.height) * target_height as f32)
            .ceil()
            .clamp((top + 1) as f32, target_height as f32) as u32;

        CameraViewportPixels {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }

    pub fn aspect(self, target_width: u32, target_height: u32) -> f32 {
        let rect = self.pixel_rect(target_width, target_height);
        rect.width as f32 / rect.height.max(1) as f32
    }
}

impl Default for CameraViewport {
    fn default() -> Self {
        Self::FULL
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraViewportPixels {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub type CameraViewportProvider =
    fn(world: &World, viewports: &mut HashMap<Entity, CameraViewport>);
pub type CameraTargetValidator = fn(world: &World, target: Entity) -> bool;

#[derive(Default)]
pub struct CameraViewportProviders {
    viewport_providers: Vec<CameraViewportProvider>,
    target_validators: Vec<CameraTargetValidator>,
}

impl Resource for CameraViewportProviders {}

impl CameraViewportProviders {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_viewport_provider(&mut self, provider: CameraViewportProvider) {
        self.viewport_providers.push(provider);
    }

    pub fn register_target_validator(&mut self, validator: CameraTargetValidator) {
        self.target_validators.push(validator);
    }

    pub fn collect_viewports(
        &self,
        world: &World,
        viewports: &mut HashMap<Entity, CameraViewport>,
    ) {
        for provider in &self.viewport_providers {
            provider(world, viewports);
        }
    }

    pub fn is_target_camera(&self, world: &World, target: Entity) -> bool {
        self.target_validators
            .iter()
            .any(|validator| validator(world, target))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentRenderCamera {
    pub entity: Option<Entity>,
    pub is_main: bool,
    pub target_texture: Option<u64>,
}

impl Resource for CurrentRenderCamera {}

pub fn collect_camera_viewports(world: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
    viewports.clear();
    if let Some(providers) = world.get_resource::<CameraViewportProviders>() {
        providers.collect_viewports(world, viewports);
    }
}

pub fn is_camera_target(world: &World, target: Entity) -> bool {
    world
        .get_resource::<CameraViewportProviders>()
        .is_some_and(|providers| providers.is_target_camera(world, target))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderViewSpace {
    World3D,
    World2D,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentRenderView {
    pub entity: Option<Entity>,
    pub space: RenderViewSpace,
    pub view_projection: Mat4,
    pub camera_rotation: Quat,
    pub target_texture: Option<u64>,
}

impl Resource for CurrentRenderView {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurrentRenderCameraOutput {
    pub clear_mode: CameraClearMode,
    pub clears_color: bool,
    pub clears_depth: bool,
    pub draws_skybox: bool,
}

impl Resource for CurrentRenderCameraOutput {}
