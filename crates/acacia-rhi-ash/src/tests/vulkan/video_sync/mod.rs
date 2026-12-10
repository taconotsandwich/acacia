use std::{collections::HashMap, sync::Arc};

use acacia_rhi::{
    CommandPosition, CommandSite, TextureAccess, TextureAspect, TextureHandle, TextureSubresourceRange, TextureUse,
};
use ash::vk::{self, Handle as _};

use super::{
    PendingVideoSyncs, VideoFrameSync, match_plan_textures, queue_family_acquire_source, video_acquire_barrier,
};

fn handle(index: u32) -> TextureHandle {
    TextureHandle::from_parts(index, 1).expect("test texture handle")
}

fn access(texture: TextureHandle) -> TextureAccess {
    TextureAccess {
        position: CommandPosition {
            operation: 0,
            site: CommandSite::PassBegin,
        },
        texture,
        aspect: TextureAspect::Plane0,
        range: TextureSubresourceRange {
            base_mip_level: 0,
            mip_level_count: 1,
            base_array_layer: 0,
            array_layer_count: 1,
        },
        usage: TextureUse::SampledRead,
    }
}

#[test]
fn pending_video_syncs_replaces_peeks_and_commits_by_generation() {
    let store = PendingVideoSyncs::default();
    let tex_a = handle(1);
    let tex_b = handle(2);
    let sem1 = vk::Semaphore::from_raw(101);
    let sem2 = vk::Semaphore::from_raw(102);

    assert_eq!(
        store.queue(VideoFrameSync {
            texture: tex_a,
            wait_semaphore: Some(sem1),
            src_queue_family: Some(3),
            semaphore_owner: None,
        }),
        None
    );
    // Replacing an unconsumed sync returns its unconsumed semaphore.
    assert_eq!(
        store.queue(VideoFrameSync {
            texture: tex_a,
            wait_semaphore: Some(sem2),
            src_queue_family: Some(3),
            semaphore_owner: None,
        }),
        Some(sem1)
    );
    // Peeking only matching plan textures leaves unrelated syncs untouched.
    let accesses = [access(tex_b), access(tex_a), access(tex_a)];
    let matched = store.peek_for_accesses(&accesses);
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].wait_semaphore, Some(sem2));

    // If a newer sync superseded the peeked one before commit, commit preserves it.
    let sem3 = vk::Semaphore::from_raw(103);
    assert_eq!(
        store.queue(VideoFrameSync {
            texture: tex_a,
            wait_semaphore: Some(sem3),
            src_queue_family: None,
            semaphore_owner: None,
        }),
        Some(sem2)
    );
    store.take_committed(&matched);
    let current = store.peek_for_accesses(&accesses);
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].wait_semaphore, Some(sem3));

    // Committing the matching generation removes it, and taking empty is a no-op.
    store.take_committed(&[]);
    store.take_committed(&current);
    assert!(store.peek_for_accesses(&accesses).is_empty());

    // Remove drops an unconsumed entry cleanly.
    store.queue(VideoFrameSync {
        texture: tex_b,
        wait_semaphore: Some(sem1),
        src_queue_family: None,
        semaphore_owner: Some(Arc::new(7_u32)),
    });
    store.remove(tex_b);
    assert!(store.peek_for_accesses(&accesses).is_empty());
}

#[test]
fn match_plan_textures_deduplicates_in_first_seen_order() {
    let mut entries = HashMap::new();
    let t1 = handle(1);
    let t2 = handle(2);
    let t3 = handle(3);
    entries.insert(t1, ());
    entries.insert(t3, ());

    let accesses = [access(t2), access(t3), access(t1), access(t3)];
    assert_eq!(match_plan_textures(&entries, &accesses), vec![t3, t1]);
}

#[test]
fn queue_family_acquire_source_filters_same_and_absent_families() {
    assert_eq!(queue_family_acquire_source(None, 0), None);
    assert_eq!(queue_family_acquire_source(Some(0), 0), None);
    assert_eq!(queue_family_acquire_source(Some(2), 0), Some(2));
}

#[test]
fn video_acquire_barrier_sets_expected_ownership_and_layout() {
    let image = vk::Image::from_raw(55);
    let barrier = video_acquire_barrier(image, 2, 0);
    assert_eq!(barrier.image, image);
    assert_eq!(barrier.old_layout, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
    assert_eq!(barrier.new_layout, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    assert_eq!(barrier.src_queue_family_index, 2);
    assert_eq!(barrier.dst_queue_family_index, 0);
    assert_eq!(barrier.src_access_mask, vk::AccessFlags::empty());
    assert_eq!(
        barrier.dst_access_mask,
        vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_READ
    );
    assert_eq!(barrier.subresource_range.aspect_mask, vk::ImageAspectFlags::COLOR);
    assert_eq!(barrier.subresource_range.layer_count, 1);
    assert_eq!(barrier.subresource_range.level_count, 1);
}
