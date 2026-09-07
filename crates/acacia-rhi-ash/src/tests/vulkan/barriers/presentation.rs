use super::super::super::surface_types::SurfaceFrameSynchronization;
use super::*;

fn synchronization(texture: TextureHandle) -> SurfaceFrameSynchronization {
    SurfaceFrameSynchronization {
        image_available: vk::Semaphore::null(),
        rendering_finished: vk::Semaphore::null(),
        texture,
        required_final_layout: vk::ImageLayout::PRESENT_SRC_KHR,
    }
}

fn texture_plan(texture: TextureHandle, usage: TextureUse) -> AccessPlan {
    AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            texture,
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            usage,
        )],
    }
}

#[test]
fn final_render_transition_is_an_epilogue_with_the_last_attachment_write() {
    let store = BarrierStateStore::default();
    let handle = texture(1);
    let mut lowering = store
        .lower(
            &texture_plan(handle, TextureUse::ColorAttachmentWrite),
            &FakeResources,
        )
        .unwrap();
    let command_barriers = lowering.schedule.batches.len();
    lowering
        .finish_surface(synchronization(handle), &FakeResources)
        .unwrap();
    assert_eq!(lowering.schedule.batches.len(), command_barriers);
    let final_barrier = &lowering.schedule.presentations[0];
    assert_eq!(
        final_barrier.source_stages,
        vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
    );
    assert_eq!(
        final_barrier.image.old_layout,
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
    );
    assert_eq!(
        final_barrier.image.new_layout,
        vk::ImageLayout::PRESENT_SRC_KHR
    );
    assert_eq!(
        final_barrier.image.src_access_mask,
        vk::AccessFlags::COLOR_ATTACHMENT_WRITE
    );
    assert!(final_barrier.image.dst_access_mask.is_empty());
}

#[test]
fn capture_transitions_from_rendering_to_copy_then_presentation() {
    let store = BarrierStateStore::default();
    let handle = texture(1);
    lower(
        &store,
        &texture_plan(handle, TextureUse::ColorAttachmentWrite),
    );
    let mut copy = store
        .lower(
            &texture_plan(handle, TextureUse::TransferSource),
            &FakeResources,
        )
        .unwrap();
    copy.finish_surface(synchronization(handle), &FakeResources)
        .unwrap();
    let before_copy = &copy.schedule.batches[0].images[0];
    assert_eq!(
        before_copy.old_layout,
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
    );
    assert_eq!(
        before_copy.new_layout,
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL
    );
    let final_barrier = &copy.schedule.presentations[0];
    assert_eq!(
        final_barrier.image.old_layout,
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL
    );
    assert_eq!(
        final_barrier.image.new_layout,
        vk::ImageLayout::PRESENT_SRC_KHR
    );
    assert_eq!(
        final_barrier.source_stages,
        vk::PipelineStageFlags::TRANSFER
    );
    assert_eq!(
        final_barrier.image.src_access_mask,
        vk::AccessFlags::TRANSFER_READ
    );
    store.commit(copy);
    let next = store
        .lower(
            &texture_plan(handle, TextureUse::ColorAttachmentWrite),
            &FakeResources,
        )
        .unwrap();
    assert_eq!(
        next.schedule.batches[0].images[0].old_layout,
        vk::ImageLayout::PRESENT_SRC_KHR
    );
    store.remove_texture(handle);
    let retired = store
        .lower(
            &texture_plan(handle, TextureUse::ColorAttachmentWrite),
            &FakeResources,
        )
        .unwrap();
    assert_eq!(
        retired.schedule.batches[0].images[0].old_layout,
        vk::ImageLayout::UNDEFINED
    );
}

#[test]
fn untouched_frame_can_transition_for_present_or_discard() {
    let mut lowering = BarrierStateStore::default()
        .lower(&AccessPlan::default(), &FakeResources)
        .unwrap();
    lowering
        .finish_surface(synchronization(texture(1)), &FakeResources)
        .unwrap();
    assert!(lowering.schedule.batches.is_empty());
    assert_eq!(
        lowering.schedule.presentations[0].image.old_layout,
        vk::ImageLayout::UNDEFINED
    );
    assert_eq!(
        lowering.schedule.presentations[0].image.new_layout,
        vk::ImageLayout::PRESENT_SRC_KHR
    );
}
