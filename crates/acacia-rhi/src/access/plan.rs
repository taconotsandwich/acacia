use crate::{
    validation::TextureSubresourceRange, BufferHandle, RhiResult, TextureAspect, TextureHandle,
};

use super::SubmissionCatalog;

/// Where a command sits in its submission. Positions order as their commands run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CommandPosition {
    pub operation: usize,
    pub site: CommandSite,
}

/// Declared in the order a pass runs them, which is the order they compare in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CommandSite {
    PassBegin,
    Command(usize),
    PassEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferUse {
    TransferSource,
    TransferDestination,
    UniformRead,
    StorageRead,
    StorageReadWrite,
    VertexRead,
    IndexRead,
    IndirectRead,
    QueryResolveDestination,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureUse {
    TransferSource,
    TransferDestination,
    SampledRead,
    StorageRead,
    StorageReadWrite,
    ColorAttachmentWrite,
    ColorAttachmentReadWrite,
    ResolveDestination,
    DepthStencilAttachmentReadOnly,
    DepthStencilAttachmentWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferRange {
    pub offset: u64,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferAccess {
    pub position: CommandPosition,
    pub buffer: BufferHandle,
    pub range: BufferRange,
    pub usage: BufferUse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureAccess {
    pub position: CommandPosition,
    pub texture: TextureHandle,
    pub range: TextureSubresourceRange,
    pub aspect: TextureAspect,
    pub usage: TextureUse,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccessPlan {
    pub buffers: Vec<BufferAccess>,
    pub textures: Vec<TextureAccess>,
}

impl AccessPlan {
    /// Records one buffer use. The handle is resolved first, so a stale handle is an error
    /// rather than a resource that silently never appears in the plan.
    pub(super) fn push_buffer(
        &mut self,
        position: CommandPosition,
        buffer: BufferHandle,
        range: BufferRange,
        usage: BufferUse,
        catalog: &dyn SubmissionCatalog,
    ) -> RhiResult<()> {
        catalog.resolve_buffer(buffer)?;
        self.buffers.push(BufferAccess {
            position,
            buffer,
            range,
            usage,
        });
        Ok(())
    }
}
