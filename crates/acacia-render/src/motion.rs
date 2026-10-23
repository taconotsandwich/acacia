//! The per-pixel motion a 3D output writes for the features that sample it.
//!
//! `motion` holds, at each pixel an object moved over, how far that surface
//! moved on screen since the previous frame: its UV now minus its UV then,
//! without either frame's jitter. Every other pixel keeps the clear's zero,
//! which no writer writes; a reader rebuilds such a pixel's motion from the
//! depth and the camera's matrices (`shaders/common/motion.wgsl`).

use acacia_gpu::TextureFormat;

/// The graph texture the object motion is written to.
pub const MOTION: &str = "motion";

/// The format of [`MOTION`]: the UV motion in red and green.
pub const MOTION_FORMAT: TextureFormat = TextureFormat::Rg16Float;
