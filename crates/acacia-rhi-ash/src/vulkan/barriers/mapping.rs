use acacia_rhi::{BufferUse, TextureUse};
use ash::vk;

use super::state::ImageAspect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AccessMapping {
    pub stages: vk::PipelineStageFlags,
    pub access: vk::AccessFlags,
    pub reads: bool,
    pub writes: bool,
}

impl AccessMapping {
    const fn read(stages: vk::PipelineStageFlags, access: vk::AccessFlags) -> Self {
        Self {
            stages,
            access,
            reads: true,
            writes: false,
        }
    }

    const fn write(stages: vk::PipelineStageFlags, access: vk::AccessFlags) -> Self {
        Self {
            stages,
            access,
            reads: false,
            writes: true,
        }
    }

    const fn read_write(stages: vk::PipelineStageFlags, access: vk::AccessFlags) -> Self {
        Self {
            stages,
            access,
            reads: true,
            writes: true,
        }
    }

    pub fn merged(self, other: Self) -> Self {
        Self {
            stages: self.stages | other.stages,
            access: self.access | other.access,
            reads: self.reads || other.reads,
            writes: self.writes || other.writes,
        }
    }

    pub fn conflicts_with(self, next: Self) -> bool {
        (self.writes && (next.reads || next.writes)) || (self.reads && next.writes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TextureMapping {
    pub access: AccessMapping,
    pub layout: vk::ImageLayout,
}

fn shader_stages() -> vk::PipelineStageFlags {
    vk::PipelineStageFlags::VERTEX_SHADER
        | vk::PipelineStageFlags::FRAGMENT_SHADER
        | vk::PipelineStageFlags::COMPUTE_SHADER
}

pub(super) fn buffer_mapping(usage: BufferUse) -> AccessMapping {
    match usage {
        BufferUse::TransferSource => AccessMapping::read(
            vk::PipelineStageFlags::TRANSFER,
            vk::AccessFlags::TRANSFER_READ,
        ),
        BufferUse::TransferDestination | BufferUse::QueryResolveDestination => {
            AccessMapping::write(
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::TRANSFER_WRITE,
            )
        }
        BufferUse::UniformRead => {
            AccessMapping::read(shader_stages(), vk::AccessFlags::UNIFORM_READ)
        }
        BufferUse::StorageRead => {
            AccessMapping::read(shader_stages(), vk::AccessFlags::SHADER_READ)
        }
        BufferUse::StorageReadWrite => AccessMapping::read_write(
            shader_stages(),
            vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
        ),
        BufferUse::VertexRead => AccessMapping::read(
            vk::PipelineStageFlags::VERTEX_INPUT,
            vk::AccessFlags::VERTEX_ATTRIBUTE_READ,
        ),
        BufferUse::IndexRead => AccessMapping::read(
            vk::PipelineStageFlags::VERTEX_INPUT,
            vk::AccessFlags::INDEX_READ,
        ),
        BufferUse::IndirectRead => AccessMapping::read(
            vk::PipelineStageFlags::DRAW_INDIRECT,
            vk::AccessFlags::INDIRECT_COMMAND_READ,
        ),
    }
}

pub(super) fn texture_mapping(usage: TextureUse, aspect: ImageAspect) -> TextureMapping {
    let (access, layout) = match usage {
        TextureUse::TransferSource => (
            AccessMapping::read(
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::TRANSFER_READ,
            ),
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        ),
        TextureUse::TransferDestination => (
            AccessMapping::write(
                vk::PipelineStageFlags::TRANSFER,
                vk::AccessFlags::TRANSFER_WRITE,
            ),
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        ),
        TextureUse::SampledRead => (
            AccessMapping::read(shader_stages(), vk::AccessFlags::SHADER_READ),
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        ),
        TextureUse::StorageRead => (
            AccessMapping::read(shader_stages(), vk::AccessFlags::SHADER_READ),
            vk::ImageLayout::GENERAL,
        ),
        TextureUse::StorageReadWrite => (
            AccessMapping::read_write(
                shader_stages(),
                vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
            ),
            vk::ImageLayout::GENERAL,
        ),
        TextureUse::ColorAttachmentWrite | TextureUse::ResolveDestination => (
            AccessMapping::write(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            ),
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        ),
        TextureUse::ColorAttachmentReadWrite => (
            AccessMapping::read_write(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            ),
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        ),
        TextureUse::DepthStencilAttachmentReadOnly => (
            AccessMapping::read(
                vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ,
            ),
            match aspect {
                ImageAspect::Depth => vk::ImageLayout::DEPTH_READ_ONLY_OPTIMAL,
                ImageAspect::Stencil => vk::ImageLayout::STENCIL_READ_ONLY_OPTIMAL,
                ImageAspect::Color => {
                    unreachable!("access planning assigns depth/stencil uses to matching aspects")
                }
            },
        ),
        TextureUse::DepthStencilAttachmentWrite => (
            AccessMapping::read_write(
                vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            ),
            match aspect {
                ImageAspect::Depth => vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL,
                ImageAspect::Stencil => vk::ImageLayout::STENCIL_ATTACHMENT_OPTIMAL,
                ImageAspect::Color => {
                    unreachable!("access planning assigns depth/stencil uses to matching aspects")
                }
            },
        ),
    };
    TextureMapping { access, layout }
}
