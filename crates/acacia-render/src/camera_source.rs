use acacia_core::Entity;
use acacia_ecs::{Resource, World};

use crate::camera::{CameraClearMode, CameraRenderType, CameraViewport};

/// The authored camera component family that produced a render source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CameraSourceKind {
    Camera3D,
    Camera2D,
}

/// Camera-source description consumed by viewport/compositor planning.
///
/// The render backend still owns the concrete graph execution. This struct is
/// the neutral source contract: cameras provide view order, clear policy, layer
/// masks, target, and source domain without forcing 2D to masquerade as 3D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraRenderSource {
    pub entity: Entity,
    pub kind: CameraSourceKind,
    pub priority: i32,
    pub render_type: CameraRenderType,
    pub clear_mode: CameraClearMode,
    pub viewport: CameraViewport,
    pub culling_mask: u32,
    pub target_texture: Option<u64>,
}

pub type CameraSourceProvider = fn(world: &World, sources: &mut Vec<CameraRenderSource>);

#[derive(Default)]
pub struct CameraSourceProviders {
    providers: Vec<CameraSourceProvider>,
}

impl Resource for CameraSourceProviders {}

impl CameraSourceProviders {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, provider: CameraSourceProvider) {
        self.providers.push(provider);
    }

    pub fn collect(&self, world: &World, sources: &mut Vec<CameraRenderSource>) {
        for provider in &self.providers {
            provider(world, sources);
        }
    }
}
