pub mod attenuation;
pub mod cone;
pub mod doppler;
pub mod hrtf;
pub mod listeners;
pub mod occlusion;
pub mod panning;
pub mod paths;
mod prepared_attenuation;
pub use prepared_attenuation::PreparedAttenuation;
pub mod renderers;
pub mod rooms;
pub(crate) mod speaker_output;
pub(crate) mod speakers;
pub(crate) mod voice;

use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ListenerState {
    pub position: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub velocity: Vec3,
}

impl Default for ListenerState {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            forward: Vec3::Z,
            up: Vec3::Y,
            velocity: Vec3::ZERO,
        }
    }
}

#[cfg(test)]
#[path = "../tests/spatial/extensions.rs"]
mod extensions;
