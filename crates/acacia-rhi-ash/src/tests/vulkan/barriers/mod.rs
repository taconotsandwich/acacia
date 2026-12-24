use acacia_rhi::{
    AccessPlan, BufferAccess, BufferHandle, BufferRange, BufferUse, CommandPosition, CommandSite, RhiResult,
    TextureAccess, TextureAspect, TextureHandle, TextureSubresourceRange, TextureUse,
};
use ash::vk::{self, Handle as _};

use super::{
    BarrierImage, BarrierResourceCatalog, BarrierSchedule, BarrierStateStore, SharedImage,
    mapping::{buffer_mapping, texture_mapping},
    state::ImageAspect,
};

#[path = "sharing.rs"]
mod sharing;

const DEPTH_STENCIL_TEXTURE_INDEX: u32 = 99;
const SHARED_TEXTURE_INDEX: u32 = 77;
const SHARED_IMAGE: SharedImage = SharedImage {
    resting: vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
    queue_family: 3,
};

struct FakeResources;

impl BarrierResourceCatalog for FakeResources {
    fn barrier_buffer(&self, handle: BufferHandle) -> RhiResult<vk::Buffer> {
        Ok(vk::Buffer::from_raw(handle.value()))
    }

    fn barrier_image(&self, handle: TextureHandle) -> RhiResult<BarrierImage> {
        let aspects = if handle.index() == DEPTH_STENCIL_TEXTURE_INDEX {
            vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL
        } else {
            vk::ImageAspectFlags::COLOR
        };
        Ok(BarrierImage {
            value: vk::Image::from_raw(handle.value()),
            aspects,
            shared: (handle.index() == SHARED_TEXTURE_INDEX).then_some(SHARED_IMAGE),
        })
    }
}

fn buffer(index: u32) -> BufferHandle {
    BufferHandle::from_parts(index, 1).expect("the test handle has a live generation")
}

fn texture(index: u32) -> TextureHandle {
    TextureHandle::from_parts(index, 1).expect("the test handle has a live generation")
}

fn command(operation: usize, command: usize) -> CommandPosition {
    CommandPosition {
        operation,
        site: CommandSite::Command(command),
    }
}

fn buffer_access(
    position: CommandPosition,
    buffer: BufferHandle,
    offset: u64,
    size: Option<u64>,
    usage: BufferUse,
) -> BufferAccess {
    BufferAccess {
        position,
        buffer,
        range: BufferRange { offset, size },
        usage,
    }
}

fn texture_range(
    base_mip_level: u32,
    mip_level_count: u32,
    base_array_layer: u32,
    array_layer_count: u32,
) -> TextureSubresourceRange {
    TextureSubresourceRange {
        base_mip_level,
        mip_level_count,
        base_array_layer,
        array_layer_count,
    }
}

fn texture_access(
    position: CommandPosition,
    texture: TextureHandle,
    range: TextureSubresourceRange,
    aspect: TextureAspect,
    usage: TextureUse,
) -> TextureAccess {
    TextureAccess {
        position,
        texture,
        range,
        aspect,
        usage,
    }
}

fn lower(store: &BarrierStateStore, plan: &AccessPlan) -> BarrierSchedule {
    let lowering = store.lower(plan, &FakeResources).expect("the fake access plan lowers");
    store.commit(lowering)
}

#[test]
fn storage_write_then_read_between_dispatches_emits_one_barrier() {
    let handle = buffer(1);
    let write = buffer_access(command(0, 0), handle, 0, Some(64), BufferUse::StorageReadWrite);
    let read = buffer_access(command(0, 1), handle, 0, Some(64), BufferUse::StorageRead);
    let plan = AccessPlan {
        buffers: vec![write, read, read],
        textures: Vec::new(),
    };

    let schedule = lower(&BarrierStateStore::default(), &plan);

    assert_eq!(schedule.batches.len(), 1);
    let batch = &schedule.batches[0];
    assert_eq!(batch.position, command(0, 1));
    assert_eq!(batch.buffers.len(), 1);
    assert!(batch.source_stages.contains(vk::PipelineStageFlags::COMPUTE_SHADER));
    assert!(
        batch
            .destination_stages
            .contains(vk::PipelineStageFlags::COMPUTE_SHADER)
    );
    assert!(batch.buffers[0].src_access_mask.contains(vk::AccessFlags::SHADER_WRITE));
    assert_eq!(batch.buffers[0].dst_access_mask, vk::AccessFlags::SHADER_READ);
}

#[test]
fn sampled_read_after_color_attachment_write_transitions_layout() {
    let handle = texture(2);
    let pass_begin = CommandPosition {
        operation: 0,
        site: CommandSite::PassBegin,
    };
    let plan = AccessPlan {
        buffers: Vec::new(),
        textures: vec![
            texture_access(
                pass_begin,
                handle,
                texture_range(0, 1, 0, 1),
                TextureAspect::All,
                TextureUse::ColorAttachmentWrite,
            ),
            texture_access(
                command(1, 0),
                handle,
                texture_range(0, 1, 0, 1),
                TextureAspect::All,
                TextureUse::SampledRead,
            ),
        ],
    };

    let schedule = lower(&BarrierStateStore::default(), &plan);

    assert_eq!(schedule.batches.len(), 2);
    let barrier = &schedule.batches[1].images[0];
    assert_eq!(barrier.old_layout, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
    assert_eq!(barrier.new_layout, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    assert_eq!(barrier.src_access_mask, vk::AccessFlags::COLOR_ATTACHMENT_WRITE);
    assert_eq!(barrier.dst_access_mask, vk::AccessFlags::SHADER_READ);
}

#[test]
fn transfer_destination_then_vertex_read_emits_buffer_barrier() {
    let handle = buffer(3);
    let plan = AccessPlan {
        buffers: vec![
            buffer_access(command(0, 0), handle, 32, Some(96), BufferUse::TransferDestination),
            buffer_access(command(1, 0), handle, 32, Some(96), BufferUse::VertexRead),
        ],
        textures: Vec::new(),
    };

    let schedule = lower(&BarrierStateStore::default(), &plan);

    assert_eq!(schedule.batches.len(), 1);
    let batch = &schedule.batches[0];
    assert_eq!(batch.position, command(1, 0));
    assert_eq!(batch.source_stages, vk::PipelineStageFlags::TRANSFER);
    assert_eq!(batch.destination_stages, vk::PipelineStageFlags::VERTEX_INPUT);
    assert_eq!(batch.buffers[0].offset, 32);
    assert_eq!(batch.buffers[0].size, 96);
    assert_eq!(batch.buffers[0].src_queue_family_index, vk::QUEUE_FAMILY_IGNORED);
    assert_eq!(batch.buffers[0].dst_queue_family_index, vk::QUEUE_FAMILY_IGNORED);
}

#[test]
fn write_after_read_and_write_after_write_both_emit_barriers() {
    let handle = buffer(30);
    let plan = AccessPlan {
        buffers: vec![
            buffer_access(command(0, 0), handle, 0, Some(32), BufferUse::VertexRead),
            buffer_access(command(0, 1), handle, 0, Some(32), BufferUse::IndexRead),
            buffer_access(command(0, 2), handle, 0, Some(32), BufferUse::TransferDestination),
            buffer_access(command(0, 3), handle, 0, Some(32), BufferUse::StorageReadWrite),
        ],
        textures: Vec::new(),
    };

    let schedule = lower(&BarrierStateStore::default(), &plan);

    assert_eq!(schedule.batches.len(), 2);
    assert_eq!(schedule.batches[0].position, command(0, 2));
    assert!(
        schedule.batches[0].buffers[0]
            .src_access_mask
            .contains(vk::AccessFlags::VERTEX_ATTRIBUTE_READ)
    );
    assert!(
        schedule.batches[0].buffers[0]
            .src_access_mask
            .contains(vk::AccessFlags::INDEX_READ)
    );
    assert_eq!(schedule.batches[1].position, command(0, 3));
    assert_eq!(
        schedule.batches[1].buffers[0].src_access_mask,
        vk::AccessFlags::TRANSFER_WRITE
    );
}

#[test]
fn read_after_read_transitions_when_layout_changes() {
    let handle = texture(4);
    let plan = AccessPlan {
        buffers: Vec::new(),
        textures: vec![
            texture_access(
                command(0, 0),
                handle,
                texture_range(0, 1, 0, 1),
                TextureAspect::All,
                TextureUse::StorageRead,
            ),
            texture_access(
                command(0, 1),
                handle,
                texture_range(0, 1, 0, 1),
                TextureAspect::All,
                TextureUse::SampledRead,
            ),
        ],
    };

    let schedule = lower(&BarrierStateStore::default(), &plan);

    assert_eq!(schedule.batches.len(), 2);
    let barrier = &schedule.batches[1].images[0];
    assert_eq!(barrier.old_layout, vk::ImageLayout::GENERAL);
    assert_eq!(barrier.new_layout, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    assert_eq!(barrier.src_access_mask, vk::AccessFlags::SHADER_READ);
    assert_eq!(barrier.dst_access_mask, vk::AccessFlags::SHADER_READ);
}

#[test]
fn first_discarding_use_starts_from_undefined() {
    let handle = texture(5);
    let plan = AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            handle,
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::TransferDestination,
        )],
    };

    let schedule = lower(&BarrierStateStore::default(), &plan);

    let batch = &schedule.batches[0];
    let barrier = &batch.images[0];
    assert_eq!(batch.source_stages, vk::PipelineStageFlags::TOP_OF_PIPE);
    assert_eq!(barrier.src_access_mask, vk::AccessFlags::empty());
    assert_eq!(barrier.old_layout, vk::ImageLayout::UNDEFINED);
    assert_eq!(barrier.new_layout, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
}

#[test]
fn texture_layout_persists_between_submissions() {
    let store = BarrierStateStore::default();
    let handle = texture(6);
    let first = AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            handle,
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::TransferDestination,
        )],
    };
    let second = AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            handle,
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::SampledRead,
        )],
    };

    let _first_schedule = lower(&store, &first);
    let second_schedule = lower(&store, &second);

    assert_eq!(
        second_schedule.batches[0].images[0].old_layout,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL
    );
}

#[test]
fn image_state_is_independent_per_mip_layer_and_aspect() {
    let store = BarrierStateStore::default();
    let handle = texture(DEPTH_STENCIL_TEXTURE_INDEX);
    let first = AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            handle,
            texture_range(0, 1, 0, 1),
            TextureAspect::DepthOnly,
            TextureUse::TransferDestination,
        )],
    };
    let second = AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            handle,
            texture_range(0, 2, 0, 2),
            TextureAspect::All,
            TextureUse::SampledRead,
        )],
    };

    let _first_schedule = lower(&store, &first);
    let second_schedule = lower(&store, &second);

    let images = &second_schedule.batches[0].images;
    let prior_depth = images
        .iter()
        .find(|barrier| {
            barrier.old_layout == vk::ImageLayout::TRANSFER_DST_OPTIMAL
                && barrier.subresource_range.aspect_mask == vk::ImageAspectFlags::DEPTH
        })
        .expect("the previously written depth cell keeps its layout");
    assert_eq!(prior_depth.subresource_range.base_mip_level, 0);
    assert_eq!(prior_depth.subresource_range.base_array_layer, 0);
    assert_eq!(prior_depth.subresource_range.level_count, 1);
    assert_eq!(prior_depth.subresource_range.layer_count, 1);
    assert!(images.iter().any(|barrier| {
        barrier.old_layout == vk::ImageLayout::UNDEFINED
            && barrier.subresource_range.aspect_mask == vk::ImageAspectFlags::DEPTH
    }));
    assert!(images.iter().any(|barrier| {
        barrier.old_layout == vk::ImageLayout::UNDEFINED
            && barrier.subresource_range.aspect_mask == vk::ImageAspectFlags::STENCIL
    }));
}

#[test]
fn destroying_resources_discards_their_tracked_state() {
    let store = BarrierStateStore::default();
    let buffer_handle = buffer(7);
    let texture_handle = texture(8);
    let writes = AccessPlan {
        buffers: vec![buffer_access(
            command(0, 0),
            buffer_handle,
            0,
            Some(16),
            BufferUse::TransferDestination,
        )],
        textures: vec![texture_access(
            command(0, 0),
            texture_handle,
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::TransferDestination,
        )],
    };
    let _write_schedule = lower(&store, &writes);

    store.remove_buffer(buffer_handle);
    store.remove_texture(texture_handle);

    let reads = AccessPlan {
        buffers: vec![buffer_access(
            command(0, 0),
            buffer_handle,
            0,
            Some(16),
            BufferUse::VertexRead,
        )],
        textures: vec![texture_access(
            command(0, 0),
            texture_handle,
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::SampledRead,
        )],
    };
    let schedule = lower(&store, &reads);

    assert!(schedule.batches[0].buffers.is_empty());
    assert_eq!(schedule.batches[0].images[0].old_layout, vk::ImageLayout::UNDEFINED);
}

#[test]
fn every_semantic_use_has_a_complete_vulkan_mapping() {
    let buffer_uses = [
        BufferUse::TransferSource,
        BufferUse::TransferDestination,
        BufferUse::UniformRead,
        BufferUse::StorageRead,
        BufferUse::StorageReadWrite,
        BufferUse::VertexRead,
        BufferUse::IndexRead,
        BufferUse::IndirectRead,
        BufferUse::QueryResolveDestination,
    ];
    for usage in buffer_uses {
        let mapping = buffer_mapping(usage);
        assert!(!mapping.stages.is_empty());
        assert!(!mapping.access.is_empty());
        assert!(mapping.reads || mapping.writes);
    }

    let texture_uses = [
        (TextureUse::TransferSource, ImageAspect::Color),
        (TextureUse::TransferDestination, ImageAspect::Color),
        (TextureUse::SampledRead, ImageAspect::Color),
        (TextureUse::StorageRead, ImageAspect::Color),
        (TextureUse::StorageReadWrite, ImageAspect::Color),
        (TextureUse::ColorAttachmentWrite, ImageAspect::Color),
        (TextureUse::ColorAttachmentReadWrite, ImageAspect::Color),
        (TextureUse::ResolveDestination, ImageAspect::Color),
        (TextureUse::DepthStencilAttachmentReadOnly, ImageAspect::Depth),
        (TextureUse::DepthStencilAttachmentWrite, ImageAspect::Depth),
        (TextureUse::DepthStencilAttachmentReadOnly, ImageAspect::Stencil),
        (TextureUse::DepthStencilAttachmentWrite, ImageAspect::Stencil),
    ];
    for (usage, aspect) in texture_uses {
        let mapping = texture_mapping(usage, aspect);
        assert!(!mapping.access.stages.is_empty());
        assert!(!mapping.access.access.is_empty());
        assert_ne!(mapping.layout, vk::ImageLayout::UNDEFINED);
    }

    distinct_reading_uses_never_share_a_layout(&texture_uses);
}

/// The scheduler replaces image state on an unsynchronized repeat read rather than merging it,
/// which only stays correct while a layout identifies its reading use uniquely: the replacement
/// then carries the same stages the read it replaced did, so a later writer still waits for both.
/// Two read-only uses sharing one layout would silently drop the earlier reader's stages.
fn distinct_reading_uses_never_share_a_layout(uses: &[(TextureUse, ImageAspect)]) {
    for (index, first) in uses.iter().enumerate() {
        for second in &uses[index + 1..] {
            let (first_mapping, second_mapping) =
                (texture_mapping(first.0, first.1), texture_mapping(second.0, second.1));
            let both_read_only = !first_mapping.access.writes && !second_mapping.access.writes;
            assert!(
                !(both_read_only && first_mapping.layout == second_mapping.layout),
                "{first:?} and {second:?} are both read-only in {:?}",
                first_mapping.layout
            );
        }
    }
}

#[test]
fn merge_buffer_barrier_checks_dst_access_mask() {
    let mut barriers = vec![
        vk::BufferMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(vk::Buffer::from_raw(1))
            .offset(0)
            .size(64),
    ];
    let diff_dst = vk::BufferMemoryBarrier::default()
        .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
        .dst_access_mask(vk::AccessFlags::SHADER_WRITE)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .buffer(vk::Buffer::from_raw(1))
        .offset(64)
        .size(64);
    assert!(!super::merge_buffer_barrier(&mut barriers, diff_dst));
    assert_eq!(barriers[0].size, 64);

    let mut same_dst = diff_dst;
    same_dst.dst_access_mask = vk::AccessFlags::SHADER_READ;
    assert!(super::merge_buffer_barrier(&mut barriers, same_dst));
    assert_eq!(barriers[0].size, 128);
}

#[test]
fn lower_with_video_primes_shader_read_only_state() {
    let video_tex = texture(12);
    let store = BarrierStateStore::default();
    let sample_plan = AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            video_tex,
            texture_range(0, 1, 0, 1),
            TextureAspect::Plane0,
            TextureUse::SampledRead,
        )],
    };
    let sampled = store
        .lower_with_video(&sample_plan, &FakeResources, &[video_tex])
        .expect("lowering succeeds");
    // Already in SHADER_READ_ONLY_OPTIMAL from external video sync, so sampling emits no UNDEFINED transition.
    assert!(sampled.schedule.batches.is_empty());

    let copy_plan = AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            video_tex,
            texture_range(0, 1, 0, 1),
            TextureAspect::Plane0,
            TextureUse::TransferSource,
        )],
    };
    let copied = store
        .lower_with_video(&copy_plan, &FakeResources, &[video_tex])
        .expect("lowering succeeds");
    assert_eq!(copied.schedule.batches.len(), 1);
    assert_eq!(
        copied.schedule.batches[0].source_stages,
        crate::vulkan::video_sync::video_sample_stages()
    );
    let barrier = &copied.schedule.batches[0].images[0];
    assert_eq!(barrier.old_layout, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    assert_eq!(barrier.new_layout, vk::ImageLayout::TRANSFER_SRC_OPTIMAL);
    assert_eq!(
        barrier.src_access_mask,
        crate::vulkan::video_sync::video_sample_access()
    );
}

#[test]
fn lowering_failure_rolls_back_in_place_buffer_and_image_mutations() {
    let store = BarrierStateStore::default();
    let buf = buffer(21);
    let tex_a = texture(22);
    let tex_b = texture(23);
    let seed = AccessPlan {
        buffers: vec![buffer_access(
            command(0, 0),
            buf,
            0,
            Some(16),
            BufferUse::TransferDestination,
        )],
        textures: vec![texture_access(
            command(0, 0),
            tex_a,
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::TransferDestination,
        )],
    };
    lower(&store, &seed);

    let failing = AccessPlan {
        buffers: vec![buffer_access(
            command(0, 0),
            buf,
            0,
            Some(16),
            BufferUse::StorageReadWrite,
        )],
        textures: vec![
            texture_access(
                command(0, 0),
                tex_a,
                texture_range(0, 1, 0, 1),
                TextureAspect::All,
                TextureUse::SampledRead,
            ),
            texture_access(
                command(1, 0),
                tex_b,
                texture_range(0, 1, 0, 1),
                TextureAspect::All,
                TextureUse::SampledRead,
            ),
            texture_access(
                command(1, 0),
                tex_b,
                texture_range(0, 1, 0, 1),
                TextureAspect::All,
                TextureUse::ColorAttachmentWrite,
            ),
        ],
    };
    assert!(store.lower(&failing, &FakeResources).is_err());

    let probe = AccessPlan {
        buffers: vec![buffer_access(command(0, 0), buf, 0, Some(16), BufferUse::VertexRead)],
        textures: vec![
            texture_access(
                command(0, 0),
                tex_a,
                texture_range(0, 1, 0, 1),
                TextureAspect::All,
                TextureUse::SampledRead,
            ),
            texture_access(
                command(0, 0),
                tex_b,
                texture_range(0, 1, 0, 1),
                TextureAspect::All,
                TextureUse::SampledRead,
            ),
        ],
    };
    let schedule = lower(&store, &probe);
    assert_eq!(
        schedule.batches[0].buffers[0].src_access_mask,
        vk::AccessFlags::TRANSFER_WRITE
    );
    assert_eq!(
        schedule.batches[0].images[0].old_layout,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL
    );
    assert_eq!(schedule.batches[0].images[1].old_layout, vk::ImageLayout::UNDEFINED);
}

#[test]
fn dropping_uncommitted_lowering_restores_prior_state_including_presentation() {
    let store = BarrierStateStore::default();
    let buf = buffer(31);
    let tex = texture(32);
    let seed = AccessPlan {
        buffers: vec![buffer_access(
            command(0, 0),
            buf,
            0,
            Some(16),
            BufferUse::TransferDestination,
        )],
        textures: vec![texture_access(
            command(0, 0),
            tex,
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::ColorAttachmentWrite,
        )],
    };
    lower(&store, &seed);

    {
        let mut uncommitted = store
            .lower(
                &AccessPlan {
                    buffers: vec![buffer_access(
                        command(0, 0),
                        buf,
                        0,
                        Some(16),
                        BufferUse::StorageReadWrite,
                    )],
                    textures: vec![texture_access(
                        command(0, 0),
                        tex,
                        texture_range(0, 1, 0, 1),
                        TextureAspect::All,
                        TextureUse::TransferSource,
                    )],
                },
                &FakeResources,
            )
            .unwrap();
        uncommitted
            .finish_surface(
                crate::vulkan::surface_types::SurfaceFrameSynchronization {
                    image_available: vk::Semaphore::null(),
                    rendering_finished: vk::Semaphore::null(),
                    texture: tex,
                    required_final_layout: vk::ImageLayout::PRESENT_SRC_KHR,
                },
                &FakeResources,
            )
            .unwrap();
    }

    let probe = AccessPlan {
        buffers: vec![buffer_access(command(0, 0), buf, 0, Some(16), BufferUse::VertexRead)],
        textures: vec![texture_access(
            command(0, 0),
            tex,
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::SampledRead,
        )],
    };
    let schedule = lower(&store, &probe);
    assert_eq!(
        schedule.batches[0].buffers[0].src_access_mask,
        vk::AccessFlags::TRANSFER_WRITE
    );
    assert_eq!(
        schedule.batches[0].images[0].old_layout,
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
    );
}

mod presentation;
