//! CPU-side particle storage and effects for the acacia engine.

pub mod buffer;
pub mod curve;
pub mod plugin;
pub mod rng;
pub mod shape;

pub use buffer::{ParticleBuffer, ParticleVec};
pub use curve::{Curve, CurveKey, Gradient, Lerp};
pub use rng::Rng;
pub use shape::{EmitterShape2D, EmitterShape3D, MeshSampleData};
