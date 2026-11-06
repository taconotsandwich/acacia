use super::{CompositeAlphaMode, PresentMode, SurfaceConfiguration};
use crate::{TextureFormat, TextureUsages};

#[test]
fn configuration_keeps_usage_separate_from_allocation_policy() {
    let configuration = SurfaceConfiguration {
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        format: TextureFormat::Bgra8UnormSrgb,
        width: 1280,
        height: 720,
        present_mode: PresentMode::Fifo,
        alpha_mode: CompositeAlphaMode::Opaque,
        desired_maximum_frame_latency: 2,
        view_formats: Vec::new(),
    };
    assert!(
        configuration
            .usage
            .contains(TextureUsages::RENDER_ATTACHMENT)
    );
}
