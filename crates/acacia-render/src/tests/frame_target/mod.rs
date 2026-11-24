use super::*;

#[test]
fn debug_readback_targets_include_copy_src_usage() {
    let desc = FrameTargetDescriptor::editor_viewport(0, 0).with_debug_readback();
    assert_eq!(desc.width, 1);
    assert_eq!(desc.height, 1);
    assert_eq!(desc.sample_count, 1);
    assert!(desc.usage.contains(TextureUsages::COPY_SRC));
    assert_eq!(desc.output_resource, FRAME_TARGET_GRAPH_OUTPUT);
}

#[test]
fn non_debug_readback_targets_do_not_request_copy_src() {
    let desc = FrameTargetDescriptor::game_view(1920, 1080);
    assert!(!desc.usage.contains(TextureUsages::COPY_SRC));
    assert!(desc.usage.contains(TextureUsages::RENDER_ATTACHMENT));
}

#[test]
fn imported_frame_target_uses_graph_output_name() {
    let target = FrameTarget::imported(
        FrameTargetKind::Swapchain,
        TextureHandle::PLACEHOLDER,
        0,
        0,
        TextureFormat::Rgba8UnormSrgb,
    );
    assert_eq!(target.width, 1);
    assert_eq!(target.height, 1);
    assert_eq!(target.sample_count, 1);
    assert_eq!(target.output_resource(), FRAME_TARGET_GRAPH_OUTPUT);
}

#[test]
fn frame_targets_are_single_sample_present_targets() {
    let desc = FrameTargetDescriptor::game_view(1280, 720);
    assert_eq!(desc.sample_count, 1);

    let target = FrameTarget::imported(
        FrameTargetKind::Swapchain,
        TextureHandle::PLACEHOLDER,
        1280,
        720,
        TextureFormat::Bgra8UnormSrgb,
    );
    assert_eq!(target.sample_count, 1);
}

#[test]
fn only_game_facing_kinds_show_the_screen_until_marked_off_screen() {
    let target = |kind| {
        FrameTarget::imported(
            kind,
            TextureHandle::PLACEHOLDER,
            8,
            8,
            TextureFormat::Rgba8UnormSrgb,
        )
    };
    for (kind, shows) in [
        (FrameTargetKind::Swapchain, true),
        (FrameTargetKind::GameView, true),
        (FrameTargetKind::Test, true),
        (FrameTargetKind::EditorViewport, false),
        (FrameTargetKind::Picking, false),
        (FrameTargetKind::Thumbnail, false),
    ] {
        assert_eq!(target(kind).shows_screen(), shows, "{kind:?}");
        assert!(!target(kind).off_screen().shows_screen(), "{kind:?}");
    }
}
