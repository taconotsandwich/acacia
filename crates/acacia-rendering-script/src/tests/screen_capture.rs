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
            Some(ScreenCaptureError::MissingResource("ReadbackRegistry"))
        );
    });

    bare.insert_resource(ReadbackRegistry::new());
    bare.ctx(node, |ctx| {
        assert_eq!(
            ScreenCapture::request(ctx).err(),
            Some(ScreenCaptureError::MissingResource("ScreenCaptureRequests"))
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
        assert!(!capture.has_error(ctx).unwrap());
        assert_eq!(capture.width(ctx), Err(ScreenCaptureError::NotReady));
        assert_eq!(capture.height(ctx), Err(ScreenCaptureError::NotReady));
        assert_eq!(capture.get_pixels(ctx), Err(ScreenCaptureError::NotReady));
        assert_eq!(capture.to_texture(ctx).err(), Some(ScreenCaptureError::NotReady));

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
        assert!(!capture.has_error(ctx).unwrap());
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
        assert!(!capture.has_error(ctx).unwrap());
        assert_eq!(capture.width(ctx), Err(ScreenCaptureError::AlreadyReleased));
        assert_eq!(capture.get_pixels(ctx), Err(ScreenCaptureError::AlreadyReleased));
        assert_eq!(capture.to_texture(ctx).err(), Some(ScreenCaptureError::AlreadyReleased));
        assert!(
            ctx.resource::<ReadbackRegistry>().unwrap().dropped_handles().is_empty(),
            "explicit release does not queue a drop handle"
        );
    });
}

#[test]
fn failed_capture_reports_has_error_and_drop_without_release_queues_cleanup() {
    let (mut harness, node) = harness();
    let dropped_handle = harness.ctx(node, |ctx| {
        let capture = ScreenCapture::request(ctx).unwrap();
        let handle = capture.handle;
        assert!(ctx.resource_mut::<ReadbackRegistry>().unwrap().fail(handle));
        assert!(!capture.done(ctx).unwrap());
        assert!(capture.has_error(ctx).unwrap());
        assert_eq!(capture.get_pixels(ctx), Err(ScreenCaptureError::NotReady));
        handle
    });

    harness.ctx(node, |ctx| {
        let mut readbacks = ctx.resource_mut::<ReadbackRegistry>().unwrap();
        assert_eq!(readbacks.status(dropped_handle), Some(ReadbackStatus::Error));
        assert_eq!(readbacks.drain_dropped(), 1);
        assert_eq!(readbacks.status(dropped_handle), None);
    });
}

#[script(access(call_write(ScriptScreenCapture, ScriptScreenCaptureRequest)))]
#[derive(Clone, Default)]
struct CaptureScript;

impl Update for CaptureScript {
    fn update(&mut self, ctx: &mut ScriptCtx<'_>) {
        let mut capture = ScriptScreenCapture::request(ctx).unwrap();
        assert!(!capture.done(ctx).unwrap());
        assert!(!capture.has_error(ctx).unwrap());
        assert_eq!(capture.width(ctx), Err(ScreenCaptureError::NotReady));
        capture.release(ctx).unwrap();
    }
}

#[test]
fn declared_script_can_request_poll_and_release_screen_capture() {
    let (mut harness, node) = harness();
    harness.attach(node, CaptureScript);
    harness.update();
}
