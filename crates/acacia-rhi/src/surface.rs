use std::{fmt, sync::Arc};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use serde::{Deserialize, Serialize};

use crate::{SurfaceFrameHandle, SurfaceHandle, TextureFormat, TextureHandle, TextureUsages};

pub trait WindowSurfaceTarget: HasDisplayHandle + HasWindowHandle + Send + Sync {}

impl<T> WindowSurfaceTarget for T where T: HasDisplayHandle + HasWindowHandle + Send + Sync {}

#[derive(Clone)]
pub struct SharedSurfaceTarget(Arc<dyn WindowSurfaceTarget>);

impl SharedSurfaceTarget {
    #[must_use]
    pub fn new<T>(target: Arc<T>) -> Self
    where
        T: WindowSurfaceTarget + 'static,
    {
        Self(target)
    }

    #[must_use]
    pub fn get(&self) -> &(dyn WindowSurfaceTarget + 'static) {
        self.0.as_ref()
    }
}

impl fmt::Debug for SharedSurfaceTarget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SharedSurfaceTarget")
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct SurfaceDescriptor {
    pub label: Option<String>,
    pub target: SharedSurfaceTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresentMode {
    Fifo,
    FifoRelaxed,
    Mailbox,
    Immediate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompositeAlphaMode {
    Auto,
    Opaque,
    Premultiplied,
    PostMultiplied,
    Inherit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceCapabilities {
    pub formats: Vec<TextureFormat>,
    pub present_modes: Vec<PresentMode>,
    pub alpha_modes: Vec<CompositeAlphaMode>,
    pub usages: TextureUsages,
    pub max_frame_latency: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceConfiguration {
    pub usage: TextureUsages,
    pub format: TextureFormat,
    pub width: u32,
    pub height: u32,
    pub present_mode: PresentMode,
    pub alpha_mode: CompositeAlphaMode,
    pub desired_maximum_frame_latency: u32,
    pub view_formats: Vec<TextureFormat>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceFrameInfo {
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    pub suboptimal: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SurfaceFrame {
    pub surface: SurfaceHandle,
    pub token: SurfaceFrameHandle,
    pub texture: TextureHandle,
    pub info: SurfaceFrameInfo,
}

#[cfg(test)]
mod tests {
    use super::{CompositeAlphaMode, PresentMode, SurfaceConfiguration};
    use crate::{TextureFormat, TextureUsages};

    #[test]
    fn configuration_keeps_usage_separate_from_allocation_policy() {
        let configuration = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            format: TextureFormat::Bgra8UnormSrgb,
            width: 1280,
            height: 720,
            present_mode: PresentMode::Fifo,
            alpha_mode: CompositeAlphaMode::Opaque,
            desired_maximum_frame_latency: 2,
            view_formats: Vec::new(),
        };
        assert!(configuration
            .usage
            .contains(TextureUsages::RENDER_ATTACHMENT));
    }
}
