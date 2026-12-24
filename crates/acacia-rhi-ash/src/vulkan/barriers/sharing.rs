//! Ownership transfers of shared images between this device and the other devices mapping them.
//!
//! Between submissions a shared image rests in one layout, owned by the external queue family.
//! A submission acquires it at its first use and releases it again once its last command is
//! recorded, so another process can use the image with nothing but its own submissions ordered.

use acacia_rhi::TextureHandle;
use ash::vk;

use super::{
    mapping::AccessMapping,
    state::{BarrierRollback, BarrierState, ImageAspect, ImageState, ImageSubresource},
};

/// How a shared image rests between submissions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) struct SharedImage {
    pub resting: vk::ImageLayout,
    pub queue_family: u32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct SharedUse {
    texture: TextureHandle,
    image: vk::Image,
    shared: SharedImage,
}

/// The barriers that hand the shared images a submission used back to the external queue
/// family, recorded after its last command: first the transitions back to each resting layout,
/// then the releases.
#[derive(Debug, Default)]
pub(in super::super) struct SharedReleases {
    pub textures: Vec<TextureHandle>,
    pub transition_stages: vk::PipelineStageFlags,
    pub transitions: Vec<vk::ImageMemoryBarrier<'static>>,
    pub releases: Vec<vk::ImageMemoryBarrier<'static>>,
}

/// The state of a shared image right after its acquire: resting, with the acquire's memory
/// dependency covering every later command.
fn acquired(shared: SharedImage) -> ImageState {
    ImageState {
        layout: shared.resting,
        access: AccessMapping {
            stages: vk::PipelineStageFlags::ALL_COMMANDS,
            access: vk::AccessFlags::empty(),
            reads: false,
            writes: false,
        },
    }
}

fn colour_subresource(texture: TextureHandle) -> ImageSubresource {
    ImageSubresource {
        texture,
        aspect: ImageAspect::Color,
        mip_level: 0,
        array_layer: 0,
    }
}

fn colour_range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    }
}

/// Brings a new shared image, whose contents are undefined, to its resting layout. Record it with
/// source stage `TOP_OF_PIPE` and destination stage `ALL_COMMANDS`, before its first release.
#[cfg(unix)]
pub(in super::super) fn initial_barrier(image: vk::Image, shared: SharedImage) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .src_access_mask(vk::AccessFlags::empty())
        .dst_access_mask(vk::AccessFlags::empty())
        .old_layout(vk::ImageLayout::UNDEFINED)
        .new_layout(shared.resting)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(colour_range())
}

/// Takes a resting image from the external queue family. Record it with source stage
/// `TOP_OF_PIPE` and destination stage `ALL_COMMANDS`.
pub(in super::super) fn acquire_barrier(image: vk::Image, shared: SharedImage) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .src_access_mask(vk::AccessFlags::empty())
        .dst_access_mask(vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE)
        .old_layout(shared.resting)
        .new_layout(shared.resting)
        .src_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
        .dst_queue_family_index(shared.queue_family)
        .image(image)
        .subresource_range(colour_range())
}

/// Hands a resting image to the external queue family. Record it with source stage
/// `ALL_COMMANDS` and destination stage `BOTTOM_OF_PIPE`.
pub(in super::super) fn release_barrier(image: vk::Image, shared: SharedImage) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
        .dst_access_mask(vk::AccessFlags::empty())
        .old_layout(shared.resting)
        .new_layout(shared.resting)
        .src_queue_family_index(shared.queue_family)
        .dst_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
        .image(image)
        .subresource_range(colour_range())
}

/// Acquires a shared image this submission has not used yet: records the acquire and the
/// state it leaves, and returns that state as the previous use of the image.
pub(super) fn acquire_first_use(
    texture: TextureHandle,
    image: vk::Image,
    shared: SharedImage,
    acquires: &mut Vec<vk::ImageMemoryBarrier<'static>>,
    uses: &mut Vec<SharedUse>,
    state: &mut BarrierState,
    rollback: &mut BarrierRollback,
) -> ImageState {
    acquires.push(acquire_barrier(image, shared));
    uses.push(SharedUse { texture, image, shared });
    let acquired = acquired(shared);
    state.set_image(colour_subresource(texture), acquired, rollback);
    acquired
}

/// Returns every image this submission acquired to its resting layout and the external queue
/// family, and forgets their state: the next submission acquires them afresh.
pub(super) fn release_all(
    uses: &[SharedUse],
    state: &mut BarrierState,
    rollback: &mut BarrierRollback,
) -> SharedReleases {
    let mut releases = SharedReleases::default();
    for shared_use in uses {
        let subresource = colour_subresource(shared_use.texture);
        let current = state.image(subresource).unwrap_or(acquired(shared_use.shared));
        if current.layout != shared_use.shared.resting {
            releases.transition_stages |= current.access.stages;
            releases.transitions.push(
                vk::ImageMemoryBarrier::default()
                    .src_access_mask(current.access.access)
                    .dst_access_mask(vk::AccessFlags::empty())
                    .old_layout(current.layout)
                    .new_layout(shared_use.shared.resting)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(shared_use.image)
                    .subresource_range(colour_range()),
            );
        }
        releases
            .releases
            .push(release_barrier(shared_use.image, shared_use.shared));
        releases.textures.push(shared_use.texture);
        state.remove_texture_recorded(shared_use.texture, rollback);
    }
    releases
}
