mod batch;
mod feature;
mod gpu;
mod queue;
mod systems;
mod vertex;

pub use batch::ImmediatePrimitiveBatch;
pub use feature::{ImmediateDepthFeature, ImmediateOverlayFeature};
pub use gpu::ImmediateDrawGpu;
pub use queue::{ImmediateDrawLayer, ImmediateDrawQueue};
pub use systems::{clear_immediate_draw_queue, prepare_immediate_draw_gpu};
pub use vertex::ImmediateVertex;

#[cfg(test)]
#[path = "../tests/immediate/mod.rs"]
mod tests;
