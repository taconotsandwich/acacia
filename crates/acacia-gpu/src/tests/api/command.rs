use super::*;
use crate::test_helpers::backend::Fixture;
use acacia_rhi::{
    LoadOp, ObjectHandle, StoreOp, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDescriptor,
};

fn attachment(fixture: &Fixture, format: TextureFormat) -> (Texture, TextureView) {
    let texture = fixture
        .gpu
        .create_texture(&TextureDescriptor::new(
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            format,
            TextureUsages::RENDER_ATTACHMENT,
        ))
        .unwrap();
    let view = texture.create_view(&TextureViewDescriptor::default());
    (texture, view)
}

#[test]
fn recorded_commands_hold_their_attachment_views_until_they_are_dropped() {
    let fixture = Fixture::with_resources();
    let (color_texture, color) = attachment(&fixture, TextureFormat::Rgba8Unorm);
    let (resolve_texture, resolve) = attachment(&fixture, TextureFormat::Rgba8Unorm);
    let (depth_texture, depth) = attachment(&fixture, TextureFormat::Depth32Float);
    let views = [&color, &resolve, &depth].map(|view| ObjectHandle::TextureView(view.raw()));
    let mut encoder = fixture.gpu.create_command_encoder(&CommandEncoderDescriptor::default());
    drop(encoder.begin_render_pass(&RenderPassDescriptor {
        color_attachments: &[Some(RenderPassColorAttachment {
            view: &color,
            depth_slice: None,
            resolve_target: Some(&resolve),
            ops: AttachmentOps {
                load: LoadOp::Load,
                store: StoreOp::Store,
            },
        })],
        depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
            view: &depth,
            depth_ops: None,
            stencil_ops: None,
        }),
        ..Default::default()
    }));
    drop((color, resolve, depth));
    let (_packet, resources) = encoder.finish().into_parts();

    for texture in [&color_texture, &resolve_texture, &depth_texture] {
        assert!(resources.references_texture(texture.raw()));
    }
    let retired = |view: &ObjectHandle| fixture.raw.state().retired.contains(view);
    assert!(
        !views.iter().any(retired),
        "a recorded view outlives its caller's handle"
    );
    drop(resources);
    assert!(views.iter().all(retired), "the last holder destroys each view");
}
