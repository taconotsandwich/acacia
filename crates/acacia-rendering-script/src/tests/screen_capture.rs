use acacia_gpu::{ReadbackRegistry, RuntimeTextureRegistry, TextureFormat};
use acacia_render::ScreenCaptureRequests;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{Update, script};

use super::*;
use crate::script::{ScreenCapture as ScriptScreenCapture, ScreenCaptureRequest as ScriptScreenCaptureRequest};

fn harness() -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(ScreenCaptureRequests::default());
    harness.insert_resource(ReadbackRegistry::new());
    harness.insert_resource(RuntimeTextureRegistry::new());
    let node = harness.spawn();
    (harness, node)
}

#[test]
fn missing_resources_return_error() {
    let mut bare = ScriptHarness::new();
    let node = bare.spawn();
    bare.ctx(node, |ctx| {
        assert_eq!(
            ScreenCapture::request(ctx).err(),
            Some(ReadbackError::ReadbackUnavailable)
        );
    });

    bare.insert_resource(ReadbackRegistry::new());
    bare.ctx(node, |ctx| {
        assert_eq!(
            ScreenCapture::request(ctx).err(),
            Some(ReadbackError::ReadbackUnavailable)
        );
    });
}

#[test]
fn screen_capture_lifecycle_reads_pixels_builds_texture_and_releases() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let mut capture = ScreenCapture::request(ctx).unwrap();
        assert!(ctx.resource::<ScreenCaptureRequests>().unwrap().is_waiting());
        assert!(!capture.done(ctx).unwrap());
        assert_eq!(capture.error(ctx), Ok(None));
        assert_eq!(capture.width(ctx), Err(ReadbackError::NotReady));
        assert_eq!(capture.height(ctx), Err(ReadbackError::NotReady));
        assert_eq!(capture.get_pixels(ctx), Err(ReadbackError::NotReady));
        assert_eq!(capture.to_texture(ctx).err(), Some(ReadbackError::NotReady));

        let rgba = vec![
            255, 0, 0, 255, // (0, 0)
            0, 255, 0, 255, // (1, 0)
            0, 0, 255, 255, // (0, 1)
            255, 255, 0, 255, // (1, 1)
        ];
        assert!(
            ctx.resource_mut::<ReadbackRegistry>()
                .unwrap()
                .complete_image(capture.handle, (2, 2), rgba.clone())
        );

        assert!(capture.done(ctx).unwrap());
        assert_eq!(capture.error(ctx), Ok(None));
        assert_eq!(capture.width(ctx), Ok(2));
        assert_eq!(capture.height(ctx), Ok(2));
        assert_eq!(capture.get_pixels(ctx), Ok(rgba.clone()));

        let texture = capture.to_texture(ctx).unwrap();
        assert_eq!(texture.width(), 2);
        assert_eq!(texture.height(), 2);
        assert_eq!(
            crate::engine::runtime_texture_format(&texture),
            TextureFormat::Rgba8UnormSrgb
        );
        assert_eq!(texture.get_pixels(ctx).unwrap(), rgba);

        capture.release(ctx).unwrap();
        capture.release(ctx).unwrap();
        assert!(!capture.done(ctx).unwrap());
        assert_eq!(capture.error(ctx), Ok(None));
        assert_eq!(capture.width(ctx), Err(ReadbackError::AlreadyReleased));
        assert_eq!(capture.get_pixels(ctx), Err(ReadbackError::AlreadyReleased));
        assert_eq!(capture.to_texture(ctx).err(), Some(ReadbackError::AlreadyReleased));
        assert!(
            ctx.resource::<ReadbackRegistry>().unwrap().dropped_handles().is_empty(),
            "explicit release does not queue a drop handle"
        );
    });
}

#[test]
fn failed_capture_says_why_and_drop_without_release_queues_cleanup() {
    let (mut harness, node) = harness();
    let dropped_handle = harness.ctx(node, |ctx| {
        let capture = ScreenCapture::request(ctx).unwrap();
        let handle = capture.handle;
        assert!(
            ctx.resource_mut::<ReadbackRegistry>()
                .unwrap()
                .fail(handle, ReadbackError::ScreenNotCopyable)
        );
        assert!(!capture.done(ctx).unwrap());
        assert_eq!(capture.error(ctx), Ok(Some(ReadbackError::ScreenNotCopyable)));
        assert_eq!(capture.width(ctx), Err(ReadbackError::ScreenNotCopyable));
        assert_eq!(capture.get_pixels(ctx), Err(ReadbackError::ScreenNotCopyable));
        assert_eq!(capture.to_texture(ctx).err(), Some(ReadbackError::ScreenNotCopyable));
        handle
    });

    harness.ctx(node, |ctx| {
        let mut readbacks = ctx.resource_mut::<ReadbackRegistry>().unwrap();
        assert_eq!(
            readbacks.status(dropped_handle),
            Some(ReadbackStatus::Failed(ReadbackError::ScreenNotCopyable))
        );
        assert_eq!(readbacks.drain_dropped(), 1);
        assert_eq!(readbacks.status(dropped_handle), None);
    });
}

#[test]
fn a_capture_that_cannot_become_a_texture_says_so() {
    let (mut harness, node) = harness();
    harness.ctx(node, |ctx| {
        let capture = ScreenCapture::request(ctx).unwrap();
        assert!(
            ctx.resource_mut::<ReadbackRegistry>()
                .unwrap()
                .complete_image(capture.handle, (2, 2), vec![0; 4])
        );
        assert_eq!(capture.to_texture(ctx).err(), Some(ReadbackError::TextureNotCreated));
    });
}

#[script(access(call_write(ScriptScreenCapture, ScriptScreenCaptureRequest)))]
#[derive(Clone, Default)]
struct CaptureScript;

impl Update for CaptureScript {
    fn update(&mut self, ctx: &mut ScriptCtx<'_>) {
        let mut capture = ScriptScreenCapture::request(ctx).unwrap();
        assert!(!capture.done(ctx).unwrap());
        assert_eq!(capture.error(ctx), Ok(None));
        assert_eq!(capture.width(ctx), Err(ReadbackError::NotReady));
        capture.release(ctx).unwrap();
    }
}

#[test]
fn declared_script_can_request_poll_and_release_screen_capture() {
    let (mut harness, node) = harness();
    harness.attach(node, CaptureScript);
    harness.update();
}
