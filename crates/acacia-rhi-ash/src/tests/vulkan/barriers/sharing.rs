use acacia_rhi::{AccessPlan, CommandPosition, CommandSite, TextureAspect, TextureUse};
use ash::vk;

use super::{
    BarrierStateStore, SHARED_TEXTURE_INDEX, command, lower, texture, texture_access, texture_range,
};

fn drawn_then_copied() -> AccessPlan {
    let handle = texture(SHARED_TEXTURE_INDEX);
    let pass_begin = CommandPosition {
        operation: 0,
        site: CommandSite::PassBegin,
    };
    AccessPlan {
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
                TextureUse::TransferSource,
            ),
        ],
    }
}

#[test]
fn a_shared_image_is_acquired_at_its_first_use_and_released_after_its_last() {
    let schedule = lower(&BarrierStateStore::default(), &drawn_then_copied());

    let first = &schedule.batches[0];
    assert_eq!(first.acquires.len(), 1);
    let acquire = &first.acquires[0];
    assert_eq!(acquire.src_queue_family_index, vk::QUEUE_FAMILY_EXTERNAL);
    assert_eq!(acquire.dst_queue_family_index, 3);
    assert_eq!(
        acquire.old_layout,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    );
    assert_eq!(
        acquire.new_layout,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    );
    assert_eq!(
        first.images[0].old_layout,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    );
    assert_eq!(
        first.images[0].new_layout,
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
    );
    assert!(
        schedule.batches[1..]
            .iter()
            .all(|batch| batch.acquires.is_empty())
    );

    let shared = &schedule.shared;
    assert_eq!(shared.textures, vec![texture(SHARED_TEXTURE_INDEX)]);
    assert_eq!(shared.transitions.len(), 1);
    assert_eq!(
        shared.transitions[0].old_layout,
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL
    );
    assert_eq!(
        shared.transitions[0].new_layout,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    );
    assert!(
        shared
            .transition_stages
            .contains(vk::PipelineStageFlags::TRANSFER)
    );
    assert_eq!(shared.releases.len(), 1);
    let release = &shared.releases[0];
    assert_eq!(release.src_queue_family_index, 3);
    assert_eq!(release.dst_queue_family_index, vk::QUEUE_FAMILY_EXTERNAL);
    assert_eq!(
        release.old_layout,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    );
    assert_eq!(
        release.new_layout,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    );
}

#[test]
fn every_submission_acquires_a_shared_image_afresh() {
    let store = BarrierStateStore::default();
    lower(&store, &drawn_then_copied());
    let again = lower(&store, &drawn_then_copied());

    assert_eq!(again.batches[0].acquires.len(), 1);
    assert_eq!(
        again.batches[0].images[0].old_layout,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
    );
    assert_eq!(again.shared.releases.len(), 1);
}

#[test]
fn a_shared_image_used_in_its_resting_layout_is_only_acquired_and_released() {
    let plan = AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            texture(SHARED_TEXTURE_INDEX),
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::SampledRead,
        )],
    };

    let schedule = lower(&BarrierStateStore::default(), &plan);

    assert_eq!(schedule.batches.len(), 1);
    assert_eq!(schedule.batches[0].acquires.len(), 1);
    assert!(schedule.batches[0].images.is_empty());
    assert!(schedule.shared.transitions.is_empty());
    assert_eq!(schedule.shared.releases.len(), 1);
}

#[test]
fn an_image_nobody_else_maps_is_never_handed_over() {
    let plan = AccessPlan {
        buffers: Vec::new(),
        textures: vec![texture_access(
            command(0, 0),
            texture(5),
            texture_range(0, 1, 0, 1),
            TextureAspect::All,
            TextureUse::SampledRead,
        )],
    };

    let schedule = lower(&BarrierStateStore::default(), &plan);

    assert!(
        schedule
            .batches
            .iter()
            .all(|batch| batch.acquires.is_empty())
    );
    assert!(schedule.shared.textures.is_empty());
    assert!(schedule.shared.releases.is_empty());
}
