//! The pixels a jittered 3D output resolves from its current frame alone.
//!
//! A feature that resolves over frames (see
//! [`AcaciaRenderFeature::jitter`](crate::AcaciaRenderFeature::jitter)) leans on the
//! motion of each surface to find it in its history. What draws without
//! motion and without the jitter, such as the immediate debug primitives,
//! has neither: its history sits where it was, and blending toward it
//! smears it. A pass drawing such pixels in a jittered output writes, into
//! `reactive`, how much of each pixel it covered, and the resolve takes
//! that share of the pixel from the current frame. Every other pixel keeps
//! the clear's zero and resolves as usual.

use acacia_rhi::TextureFormat;

/// The graph texture the reactive coverage is written to.
pub const REACTIVE: &str = "reactive";

/// The format of [`REACTIVE`]: the coverage in red, 0 to 1.
pub const REACTIVE_FORMAT: TextureFormat = TextureFormat::R8Unorm;
