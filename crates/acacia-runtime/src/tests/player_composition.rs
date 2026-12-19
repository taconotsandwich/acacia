use super::*;

#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
#[test]
fn apply_renderers_rejects_malformed_baked_renderer() {
    let renderer_id = acacia_core::AssetId::from_stable_name("player-composition-malformed-renderer");
    let composition = PlayerComposition::new(
        Vec::new(),
        acacia_loader::RendererManifest {
            renderers: vec![acacia_loader::BakedRenderer {
                id: renderer_id,
                pipeline: vec![0xFF, 0x00, 0x13, 0x37],
            }],
            default_camera3d: Some(renderer_id),
            default_camera2d: None,
        },
        PlayerOutput::Window,
    );
    let mut app = App::new();

    let error = composition
        .apply_renderers(&mut app)
        .expect_err("a malformed baked renderer must fail PlayerComposition::apply_renderers");
    assert!(
        matches!(
            error,
            PlayerCompositionError::MalformedBakedRenderer(acacia_render::RenderConfigError::Binary(
                acacia_binary::BinaryError::Deserialize(_)
            ))
        ),
        "unexpected error: {error}"
    );
}

#[cfg(any(not(feature = "acacia-rendering"), feature = "server"))]
#[test]
fn a_player_without_a_renderer_and_a_server_assemble_no_renderers() {
    let renderer_id = acacia_core::AssetId::from_stable_name("player-composition-ignored-renderer");
    let composition = PlayerComposition::new(
        Vec::new(),
        acacia_loader::RendererManifest {
            renderers: vec![acacia_loader::BakedRenderer {
                id: renderer_id,
                pipeline: vec![0xFF, 0x00, 0x13, 0x37],
            }],
            default_camera3d: Some(renderer_id),
            default_camera2d: None,
        },
        PlayerOutput::Window,
    );
    let mut app = App::new();

    assert!(composition.apply_renderers(&mut app).is_ok());
}
