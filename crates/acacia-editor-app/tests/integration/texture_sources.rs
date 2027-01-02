//! The frames the viewports publish are textures the UI samples as they are:
//! made on the device the UI draws with, in a format it takes, and drawn
//! again into the textures the UI is done with.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::viewport_contract::Presentation;
use acacia_gpu::MAX_TEXTURE_EXCHANGE_SLOTS;
use acacia_ui_paint::{
    UIDynamicFrame, UIDynamicFramePayload, UIDynamicImageSources, UIDynamicSourceFormat, UIDynamicSourceId,
    UIDynamicTextureFrame,
};

use super::*;

#[test]
fn every_presented_frame_is_a_texture_the_ui_samples() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        eprintln!("skipping viewport texture source test: no GPU adapter available");
        return;
    };
    let source = UIDynamicSourceId::new(acacia_core::engine::window_id_from_raw(1), Entity::new(1, 1));
    let mut sources = UIDynamicImageSources::new();
    sources.register(source, UIDynamicSourceFormat::Texture);
    for surface in [ViewportSurfaceKind::EditorWorld, ViewportSurfaceKind::RuntimeGameView] {
        let mut renderer = ViewportRenderer::new_with_gpu(WIDTH, HEIGHT, gpu.clone());
        renderer
            .apply_authored_renderer(&acacia_loader::RendererManifest::default())
            .unwrap();
        let published = renderer.published_frames();
        // The UI draws every frame it is handed before the next one is drawn.
        for _ in 0..3 * MAX_TEXTURE_EXCHANGE_SLOTS {
            let Presentation::Published(_) = renderer.present(surface) else {
                panic!("{surface:?} drew no frame though the UI was done with every texture");
            };
            let frames = published
                .consumer()
                .expect("the presented frame's exchange is published");
            let frame = frames.latest().expect("the presented frame is shown");
            assert_eq!(frame.device, gpu.id(), "{surface:?} drew on another device");
            let offered = UIDynamicFrame {
                width: frame.width,
                height: frame.height,
                revision: frame.generation,
                payload: UIDynamicFramePayload::Texture(UIDynamicTextureFrame {
                    frame: &frame,
                    consumer: &frames,
                }),
            };
            let admitted = sources.admit(source, &offered);
            assert!(
                matches!(admitted, Ok(UIDynamicSourceFormat::Texture)),
                "the UI refused {surface:?}'s {:?} frame: {admitted:?}",
                frame.format
            );
            let drawn = gpu
                .poll_wait()
                .expect("wait for the device")
                .latest_completed
                .expect("the frame was drawn");
            frames.mark_sampled(frame.generation, drawn);
        }
    }
}
