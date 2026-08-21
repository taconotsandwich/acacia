use super::*;

fn capabilities() -> SurfaceCapabilities {
    SurfaceCapabilities {
        formats: vec![TextureFormat::Bgra8UnormSrgb],
        present_modes: vec![PresentMode::Fifo],
        alpha_modes: vec![
            CompositeAlphaMode::Opaque,
            CompositeAlphaMode::Premultiplied,
        ],
        usages: TextureUsages::RENDER_ATTACHMENT,
        max_frame_latency: Some(2),
    }
}

#[test]
fn transparent_surface_prefers_premultiplied_alpha() {
    let config = surface_configuration(
        &capabilities(),
        640,
        480,
        true,
        TextureUsages::empty(),
        SurfaceAlpha::Transparent,
    )
    .unwrap();

    assert_eq!(config.alpha_mode, CompositeAlphaMode::Premultiplied);
}

#[test]
fn ordinary_surface_prefers_opaque_alpha() {
    let config = surface_configuration(
        &capabilities(),
        640,
        480,
        true,
        TextureUsages::empty(),
        SurfaceAlpha::Opaque,
    )
    .unwrap();

    assert_eq!(config.alpha_mode, CompositeAlphaMode::Opaque);
}

#[test]
fn window_transparency_maps_onto_the_alpha_intent() {
    assert_eq!(
        SurfaceAlpha::from_transparency(true),
        SurfaceAlpha::Transparent
    );
    assert_eq!(SurfaceAlpha::from_transparency(false), SurfaceAlpha::Opaque);
}
