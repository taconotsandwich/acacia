use crate::resource::VirtualResourceId;

/// Index into `RenderGraph::passes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PassId(pub(crate) u32);

/// Whether a pass uses the render or compute pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassKind {
    Render,
    Compute,
}

/// Stencil configuration for a depth-stencil attachment.
#[derive(Debug, Clone)]
pub struct StencilPassConfig {
    pub load: wgpu::LoadOp<u32>,
    pub store: wgpu::StoreOp,
}

/// Multiview configuration for a render pass.
///
/// When set, the pass renders to `layer_count` contiguous layers of an array
/// attachment in a single pass, broadcasting each draw across all layers with
/// `@builtin(view_index)` selecting the layer in the shader. The matching
/// pipeline must be built with the same `multiview_mask` of `(1 << layer_count) - 1`.
#[derive(Debug, Clone, Copy)]
pub struct MultiviewConfig {
    pub layer_count: u32,
}

/// Describes a pass's declared inputs and outputs.
pub struct PassDescriptor {
    pub(crate) name: String,
    pub(crate) kind: PassKind,
    pub(crate) color_outputs: Vec<VirtualResourceId>,
    pub(crate) depth_output: Option<VirtualResourceId>,
    pub(crate) depth_region: Option<wgpu::Extent3d>,
    pub(crate) stencil_config: Option<StencilPassConfig>,
    pub(crate) multiview: Option<MultiviewConfig>,
    pub(crate) reads: Vec<VirtualResourceId>,
    pub(crate) buffer_writes: Vec<VirtualResourceId>,
    pub(crate) buffer_reads: Vec<VirtualResourceId>,
}

impl PassDescriptor {
    pub(crate) fn new(name: String, kind: PassKind) -> Self {
        Self {
            name,
            kind,
            color_outputs: Vec::new(),
            depth_output: None,
            depth_region: None,
            stencil_config: None,
            multiview: None,
            reads: Vec::new(),
            buffer_writes: Vec::new(),
            buffer_reads: Vec::new(),
        }
    }

    /// All resources this pass writes to.
    #[allow(dead_code)]
    pub(crate) fn all_writes(&self) -> impl Iterator<Item = VirtualResourceId> + '_ {
        self.color_outputs
            .iter()
            .copied()
            .chain(self.depth_output)
            .chain(self.buffer_writes.iter().copied())
    }

    /// All resources this pass reads from.
    pub(crate) fn all_reads(&self) -> impl Iterator<Item = VirtualResourceId> + '_ {
        self.reads
            .iter()
            .copied()
            .chain(self.buffer_reads.iter().copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_id_equality() {
        assert_eq!(PassId(0), PassId(0));
        assert_ne!(PassId(0), PassId(1));
    }

    #[test]
    fn pass_id_hash() {
        use std::collections::HashSet;
        let mut set = HashSet::new();
        set.insert(PassId(0));
        set.insert(PassId(1));
        set.insert(PassId(0));
        assert_eq!(set.len(), 2);
    }

    #[test]
    fn pass_kind_variants() {
        assert_ne!(PassKind::Render, PassKind::Compute);
    }

    #[test]
    fn pass_descriptor_new() {
        let desc = PassDescriptor::new("test".into(), PassKind::Render);
        assert_eq!(desc.name, "test");
        assert_eq!(desc.kind, PassKind::Render);
        assert!(desc.color_outputs.is_empty());
        assert!(desc.depth_output.is_none());
        assert!(desc.reads.is_empty());
        assert!(desc.buffer_writes.is_empty());
        assert!(desc.buffer_reads.is_empty());
    }

    #[test]
    fn all_writes_includes_color_depth_buffers() {
        let mut desc = PassDescriptor::new("test".into(), PassKind::Render);
        desc.color_outputs.push(VirtualResourceId(0));
        desc.color_outputs.push(VirtualResourceId(1));
        desc.depth_output = Some(VirtualResourceId(2));
        desc.buffer_writes.push(VirtualResourceId(3));
        let writes: Vec<_> = desc.all_writes().collect();
        assert_eq!(
            writes,
            vec![
                VirtualResourceId(0),
                VirtualResourceId(1),
                VirtualResourceId(2),
                VirtualResourceId(3),
            ]
        );
    }

    #[test]
    fn all_reads_includes_texture_and_buffer() {
        let mut desc = PassDescriptor::new("test".into(), PassKind::Compute);
        desc.reads.push(VirtualResourceId(0));
        desc.buffer_reads.push(VirtualResourceId(1));
        let reads: Vec<_> = desc.all_reads().collect();
        assert_eq!(reads, vec![VirtualResourceId(0), VirtualResourceId(1)]);
    }
}
