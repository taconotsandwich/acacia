use acacia_rhi::{ObjectKind, SurfaceHandle, TextureHandle, table::Table};
use ash::vk::Handle as _;

use super::super::surface_types::NativeSurfaceFrame;
use super::*;

fn frame(frames: &SurfaceFrameTable, index: u32) -> SurfaceFrameHandle {
    let texture = TextureHandle::from_parts(index, 1).unwrap();
    frames.insert(NativeSurfaceFrame {
        surface: SurfaceHandle::from_parts(index, 1).unwrap(),
        texture,
        image_index: 0,
        acquire_slot: 0,
        swapchain: vk::SwapchainKHR::from_raw(u64::from(index) + 1),
        synchronization: SurfaceFrameSynchronization {
            image_available: vk::Semaphore::from_raw(u64::from(index) * 2 + 1),
            rendering_finished: vk::Semaphore::from_raw(u64::from(index) * 2 + 2),
            texture,
            required_final_layout: vk::ImageLayout::PRESENT_SRC_KHR,
        },
        submission: FrameSubmissionState::Acquired,
    })
}

#[test]
fn rendering_waits_once_and_a_later_capture_submission_signals_presentation() {
    let frames = SurfaceFrameTable::new();
    let surfaces = Mutex::new(Table::new(ObjectKind::Surface, 11));
    let token = frame(&frames, 0);
    let synchronization = frames.get(token).unwrap().synchronization;
    let render = SurfaceSubmission::prepare(&frames, &[token, token], &[]).unwrap();
    assert_eq!(render.waits, vec![synchronization.image_available]);
    assert!(render.signals.is_empty());
    assert!(render.presentations.is_empty());
    assert_eq!(frames.get(token).unwrap().submission, FrameSubmissionState::Acquired);
    render.commit(&frames, &surfaces, SubmissionId::new(1).unwrap());

    let capture = SurfaceSubmission::prepare(&frames, &[token], &[token, token]).unwrap();
    assert!(capture.waits.is_empty());
    assert_eq!(capture.signals, vec![synchronization.rendering_finished]);
    assert_eq!(capture.presentations, vec![synchronization]);
    capture.commit(&frames, &surfaces, SubmissionId::new(2).unwrap());
    assert_eq!(
        frames.get(token).unwrap().submission,
        FrameSubmissionState::Ready(SubmissionId::new(2).unwrap())
    );
    assert!(SurfaceSubmission::prepare(&frames, &[token], &[]).is_err());
    assert!(SurfaceSubmission::prepare(&frames, &[], &[token]).is_err());
}

#[test]
fn one_submission_can_finalize_multiple_acquired_frames_without_render_commands() {
    let frames = SurfaceFrameTable::new();
    let surfaces = Mutex::new(Table::new(ObjectKind::Surface, 11));
    let first = frame(&frames, 0);
    let second = frame(&frames, 1);
    let submission = SurfaceSubmission::prepare(&frames, &[], &[first, second]).unwrap();
    assert_eq!(submission.waits.len(), 2);
    assert_eq!(submission.signals.len(), 2);
    assert_eq!(submission.presentations.len(), 2);
    let id = SubmissionId::new(7).unwrap();
    submission.commit(&frames, &surfaces, id);
    for token in [first, second] {
        assert_eq!(frames.get(token).unwrap().submission, FrameSubmissionState::Ready(id));
        assert_eq!(frames.get(token).unwrap().submission.last_submission(), Some(id));
    }
}

#[test]
fn invalid_preparation_does_not_consume_acquire_or_change_other_frames() {
    let frames = SurfaceFrameTable::new();
    let first = frame(&frames, 0);
    let stale = frame(&frames, 1);
    frames.remove(stale).unwrap();
    assert!(SurfaceSubmission::prepare(&frames, &[first], &[stale]).is_err());
    assert_eq!(frames.get(first).unwrap().submission, FrameSubmissionState::Acquired);
    let retry = SurfaceSubmission::prepare(&frames, &[first], &[first]).unwrap();
    assert_eq!(retry.waits.len(), 1);
    assert_eq!(retry.signals.len(), 1);
}
