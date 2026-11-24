mod material;
mod reflect;
mod room;
use acacia_audio_core::validation::{invalid, non_empty, unit_range};
pub use material::{AudioSurface, AudioSurfaceMaterial};
pub use reflect::{AudioReflectSettings, MultiPositionEmitter, MultiPositionMode};
pub use room::{AudioDiffractionSettings, AudioPortal, AudioRoom};
