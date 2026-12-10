use std::time::Duration;

use ash::vk::{self, Handle as _};

use super::{
    Nv12Ring, advance_ring_cursor, choose_ring_slot, needs_ring_qf_release, nv12_copy_regions, ring_copy_extent,
    ring_wait_timed_out,
};
use crate::av1::ReferenceSlots;
use crate::probe::OutputMode;
use crate::session::DPB_SLOT_COUNT;
use crate::session::commands::{PictureResourceRecord, image_to_ring_source_barriers, ring_ready_barrier};
use crate::session::{
    RingSubmitPlan, destination_release_family, plan_ring_submit, release_unshowable_slots, reset_slot_tracking,
    should_clear_showable_on_refresh, should_copy_showable_backup, should_retain_showable, showable_backup_usage,
};

#[test]
fn choose_ring_slot_wraps_from_cursor_and_reports_busy() {
    assert_eq!(choose_ring_slot(0, [true, true, true]), Some(0));
    assert_eq!(choose_ring_slot(1, [true, false, true]), Some(2));
    assert_eq!(choose_ring_slot(2, [true, false, false]), Some(0));
    assert_eq!(choose_ring_slot(2, [false, false, false]), None);
    assert_eq!(advance_ring_cursor(0), 1);
    assert_eq!(advance_ring_cursor(1), 2);
    assert_eq!(advance_ring_cursor(2), 0);
}

#[test]
fn needs_ring_qf_release_checks_handoff_and_queue_families() {
    assert!(!needs_ring_qf_release(2, 0, true));
    assert!(!needs_ring_qf_release(0, 0, false));
    assert!(needs_ring_qf_release(2, 0, false));
}

#[test]
fn ring_copy_extent_and_regions_cover_luma_and_subsampled_chroma() {
    let extent = ring_copy_extent(
        vk::Extent2D {
            width: 319,
            height: 241,
        },
        vk::Extent2D {
            width: 320,
            height: 242,
        },
    );
    assert_eq!(extent.width, 319);
    assert_eq!(extent.height, 241);

    let clamped = ring_copy_extent(
        vk::Extent2D {
            width: 400,
            height: 300,
        },
        vk::Extent2D {
            width: 320,
            height: 242,
        },
    );
    assert_eq!(clamped.width, 320);
    assert_eq!(clamped.height, 242);

    let regions = nv12_copy_regions(extent, 5, 0);
    assert_eq!(regions[0].src_subresource.aspect_mask, vk::ImageAspectFlags::PLANE_0);
    assert_eq!(regions[0].src_subresource.base_array_layer, 5);
    assert_eq!(regions[0].dst_subresource.base_array_layer, 0);
    assert_eq!(
        regions[0].extent,
        vk::Extent3D {
            width: 319,
            height: 241,
            depth: 1
        }
    );
    assert_eq!(regions[1].src_subresource.aspect_mask, vk::ImageAspectFlags::PLANE_1);
    assert_eq!(
        regions[1].extent,
        vk::Extent3D {
            width: 160,
            height: 121,
            depth: 1
        }
    );
}

#[test]
fn ring_wait_timeout_and_barrier_builders_check_all_branches() {
    assert!(!ring_wait_timed_out(
        Duration::from_millis(9),
        Duration::from_millis(10)
    ));
    assert!(ring_wait_timed_out(
        Duration::from_millis(10),
        Duration::from_millis(10)
    ));
    assert!(ring_wait_timed_out(
        Duration::from_millis(11),
        Duration::from_millis(10)
    ));

    let source = PictureResourceRecord {
        image: vk::Image::from_raw(42),
        view: vk::ImageView::null(),
        picture_base_array_layer: 0,
        image_array_layer: 2,
    };
    let (pre_skip, post_skip) = image_to_ring_source_barriers(
        source,
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        Some(vk::ImageLayout::TRANSFER_SRC_OPTIMAL),
    );
    assert!(pre_skip.is_none());
    assert!(post_skip.is_none());

    let (pre, post) = image_to_ring_source_barriers(
        source,
        vk::ImageLayout::VIDEO_DECODE_DPB_KHR,
        Some(vk::ImageLayout::VIDEO_DECODE_DPB_KHR),
    );
    let pre = pre.expect("pre barrier emitted");
    assert_eq!(pre.old_layout, vk::ImageLayout::VIDEO_DECODE_DPB_KHR);
    assert_eq!(pre.new_layout, vk::ImageLayout::TRANSFER_SRC_OPTIMAL);
    assert_eq!(
        pre.src_access_mask,
        vk::AccessFlags2::VIDEO_DECODE_READ_KHR | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR
    );
    let post = post.expect("post barrier emitted");
    assert_eq!(post.old_layout, vk::ImageLayout::TRANSFER_SRC_OPTIMAL);
    assert_eq!(post.new_layout, vk::ImageLayout::VIDEO_DECODE_DPB_KHR);
    assert_eq!(
        post.dst_access_mask,
        vk::AccessFlags2::VIDEO_DECODE_READ_KHR | vk::AccessFlags2::VIDEO_DECODE_WRITE_KHR
    );

    let same_family = ring_ready_barrier(vk::Image::from_raw(77), 0, None);
    assert_eq!(same_family.old_layout, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
    assert_eq!(same_family.new_layout, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    assert_eq!(
        same_family.dst_stage_mask,
        vk::PipelineStageFlags2::VERTEX_SHADER
            | vk::PipelineStageFlags2::FRAGMENT_SHADER
            | vk::PipelineStageFlags2::COMPUTE_SHADER
            | vk::PipelineStageFlags2::TRANSFER
    );
    assert_eq!(
        same_family.dst_access_mask,
        vk::AccessFlags2::SHADER_READ | vk::AccessFlags2::TRANSFER_READ
    );

    let cross_family = ring_ready_barrier(vk::Image::from_raw(77), 2, Some(0));
    assert_eq!(cross_family.src_queue_family_index, 2);
    assert_eq!(cross_family.dst_queue_family_index, 0);
}

#[test]
fn session_showable_and_submit_decisions_hold_without_a_device() {
    assert!(!should_retain_showable(false, 0xFF));
    assert!(!should_retain_showable(true, 0));
    assert!(should_retain_showable(true, 1));

    assert!(!should_copy_showable_backup(OutputMode::Coincide, true));
    assert!(!should_copy_showable_backup(OutputMode::Distinct, false));
    assert!(should_copy_showable_backup(OutputMode::Distinct, true));

    assert_eq!(destination_release_family(false, true, 3), None);
    assert_eq!(destination_release_family(true, false, 3), None);
    assert_eq!(destination_release_family(true, true, 3), Some(3));

    assert!(!should_clear_showable_on_refresh(0));
    assert!(should_clear_showable_on_refresh(1));
    assert_eq!(
        showable_backup_usage(),
        vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::TRANSFER_SRC
    );

    assert_eq!(plan_ring_submit(true, false, false), RingSubmitPlan::RenderDirect);
    assert_eq!(plan_ring_submit(false, true, true), RingSubmitPlan::Handoff);
    assert_eq!(plan_ring_submit(false, true, false), RingSubmitPlan::VideoOnly);
    assert_eq!(plan_ring_submit(false, false, true), RingSubmitPlan::VideoOnly);

    let mut reference_slots = ReferenceSlots::default();
    reference_slots.refresh(0b0000_0001, 2);
    let mut showable_slots = [true; DPB_SLOT_COUNT];
    release_unshowable_slots(&mut showable_slots, &reference_slots);
    for (slot, showable) in showable_slots.iter().enumerate() {
        assert_eq!(*showable, slot == 2, "slot {slot}");
    }

    let mut slot_states = [Some(9_u32); DPB_SLOT_COUNT];
    let mut needs_reset = false;
    reset_slot_tracking(
        &mut reference_slots,
        &mut slot_states,
        &mut showable_slots,
        &mut needs_reset,
    );
    assert!(needs_reset);
    assert_eq!(reference_slots.get(0), None);
    assert!(slot_states.iter().all(Option::is_none));
    assert!(showable_slots.iter().all(|&showable| !showable));
}

#[test]
fn nv12_ring_tracks_busy_slots_and_reclaims_them_after_sampling() {
    let Some(gpu) = crate::tests::gpu_or_skip() else {
        return;
    };
    let Some(interop) = gpu.vulkan_interop() else {
        return;
    };
    let Some(caps) = gpu.texture_format_capabilities(acacia_rhi::TextureFormat::Nv12) else {
        return;
    };
    let required = acacia_rhi::TextureUsages::TEXTURE_BINDING
        | acacia_rhi::TextureUsages::COPY_DST
        | acacia_rhi::TextureUsages::COPY_SRC;
    if !caps.allowed_usages.contains(required) {
        return;
    }

    let mut ring =
        Nv12Ring::create(gpu, &interop, vk::Extent2D { width: 16, height: 16 }).expect("create 3-slot Nv12 ring");
    assert!(ring.slot_is_spare(0).expect("spare check"));

    let s0 = ring.acquire_spare(&Default::default()).expect("slot 0");
    let f0 = ring.publish(s0);
    ring.consumer().mark_lent(f0.generation);

    let s1 = ring.acquire_spare(&Default::default()).expect("slot 1");
    let f1 = ring.publish(s1);
    ring.consumer().mark_lent(f1.generation);

    let s2 = ring.acquire_spare(&Default::default()).expect("slot 2");
    let _f2 = ring.publish(s2);

    assert!(!ring.slot_is_spare(0).expect("lent slot 0 is busy"));
    assert!(!ring.slot_is_spare(1).expect("lent slot 1 is busy"));
    assert!(!ring.slot_is_spare(2).expect("latest slot 2 is busy"));

    let submission = gpu
        .submit(
            gpu.create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
                label: Some("nv12 ring sample"),
            })
            .finish(),
        )
        .expect("empty submit");
    ring.consumer().mark_sampled(f0.generation, submission);
    gpu.poll_wait().expect("poll wait");

    assert!(ring.slot_is_spare(0).expect("sampled slot 0 is spare again"));
    let reused = ring.acquire_spare(&Default::default()).expect("reacquire slot 0");
    assert_eq!(reused.index(), 0);
}
