use crate::resource::VirtualResourceId;
use acacia_rhi::{Color, Extent3d, LoadOp, StoreOp};

/// Index into `RhiRenderGraph::passes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PassId(pub(crate) u32);

impl PassId {
    /// Position of this pass in its graph's declaration order.
    pub fn value(self) -> usize {
        self.0 as usize
    }
}

/// Whether a pass uses the render or compute pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassKind {
    Render,
    Compute,
}

/// Stencil configuration for a depth-stencil attachment.
#[derive(Debug, Clone)]
pub struct StencilPassConfig {
    pub load: LoadOp<u32>,
    pub store: StoreOp,
}

/// Multiview configuration for a render pass.
///
/// When set, the pass renders to a contiguous *window* of `layer_count` array
/// layers -- `[base_layer, base_layer + layer_count)` -- of its (D2Array) depth
/// attachment in a single pass, broadcasting each draw across the window with
/// `@builtin(view_index)` selecting the layer in the shader. `view_index` is
/// 0-based within the pass, so the physical layer written is
/// `base_layer + view_index`. The matching pipeline must be built with the same
/// `multiview_mask` of `(1 << layer_count) - 1` (plain `Features::MULTIVIEW`
/// requires the full contiguous mask).
///
/// `base_layer` defaults to `0` (set via `set_multiview`), which renders the
/// first `layer_count` layers of the array -- identical to a full-array pass.
/// A nonzero `base_layer` (set via `set_multiview_window`) lets several passes
/// each target a disjoint window of one larger array, keeping every pass within
/// the adapter's `max_multiview_view_count`.
#[derive(Debug, Clone, Copy)]
pub struct MultiviewConfig {
    /// First physical array layer this pass renders to.
    pub base_layer: u32,
    /// Number of contiguous layers (views) in the window. The executor derives
    /// the pass's `multiview_mask` as `(1 << layer_count) - 1`, which the
    /// pipeline must match.
    pub layer_count: u32,
}

/// Describes a pass's declared inputs and outputs.
pub struct PassDescriptor {
    pub(crate) kept: bool,
    pub(crate) name: String,
    pub(crate) kind: PassKind,
    pub(crate) has_side_effects: bool,
    pub(crate) color_outputs: Vec<VirtualResourceId>,
    /// Color outputs that clear to their own color instead of the graph's.
    pub(crate) color_clears: Vec<(VirtualResourceId, Color)>,
    pub(crate) depth_output: Option<VirtualResourceId>,
    /// This depth output clears independently of the camera depth policy.
    pub(crate) clear_depth: bool,
    /// Depth clear value used when [`Self::clear_depth`] is set.
    pub(crate) depth_clear_value: f32,
    pub(crate) depth_region: Option<Extent3d>,
    pub(crate) stencil_config: Option<StencilPassConfig>,
    pub(crate) multiview: Option<MultiviewConfig>,
    /// A single depth-array layer attached without multiview.
    pub(crate) depth_layer: Option<u32>,
    pub(crate) reads: Vec<VirtualResourceId>,
    /// The textures this pass binds to sample, from its `read` calls: not
    /// the depth it attaches, nor the reads that only order it after a
    /// previous writer.
    pub(crate) sampled: Vec<VirtualResourceId>,
    /// Texture attachments sampled before resolving their individual samples.
    pub(crate) sampled_multisampled: Vec<VirtualResourceId>,
    pub(crate) buffer_writes: Vec<VirtualResourceId>,
    pub(crate) buffer_reads: Vec<VirtualResourceId>,
}

impl PassDescriptor {
    pub(crate) fn new(name: String, kind: PassKind) -> Self {
        Self {
            kept: false,
            name,
            kind,
            has_side_effects: false,
            color_outputs: Vec::new(),
            color_clears: Vec::new(),
            depth_output: None,
            clear_depth: false,
            depth_clear_value: 1.0,
            depth_region: None,
            stencil_config: None,
            multiview: None,
            depth_layer: None,
            reads: Vec::new(),
            sampled: Vec::new(),
            sampled_multisampled: Vec::new(),
            buffer_writes: Vec::new(),
            buffer_reads: Vec::new(),
        }
    }

    /// All resources this pass writes to.
    pub(crate) fn all_writes(&self) -> impl Iterator<Item = VirtualResourceId> + '_ {
        self.color_outputs
            .iter()
            .copied()
            .chain(self.depth_output)
            .chain(self.buffer_writes.iter().copied())
    }

    /// All resources this pass reads from.
    pub(crate) fn all_reads(&self) -> impl Iterator<Item = VirtualResourceId> + '_ {
        self.reads.iter().copied().chain(self.buffer_reads.iter().copied())
    }

    /// The color a color output clears to in place of the graph's.
    pub(crate) fn color_clear(&self, resource: VirtualResourceId) -> Option<Color> {
        self.color_clears
            .iter()
            .find(|(id, _)| *id == resource)
            .map(|(_, color)| *color)
    }

    /// Declared name of this pass.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether this pass uses the render or the compute pipeline.
    pub fn kind(&self) -> PassKind {
        self.kind
    }

    /// Buffers this pass reads, in declaration order.
    pub fn buffer_reads(&self) -> &[VirtualResourceId] {
        &self.buffer_reads
    }

    /// Buffers this pass writes, in declaration order.
    pub fn buffer_writes(&self) -> &[VirtualResourceId] {
        &self.buffer_writes
    }
}

#[cfg(test)]
#[path = "tests/pass/mod.rs"]
mod tests;
