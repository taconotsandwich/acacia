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
        ColorSpace::Linear,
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
        ColorSpace::Linear,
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

fn configured_format(formats: &[TextureFormat], color_space: ColorSpace) -> TextureFormat {
    let capabilities = SurfaceCapabilities {
        formats: formats.to_vec(),
        ..capabilities()
    };
    surface_configuration(
        &capabilities,
        640,
        480,
        true,
        TextureUsages::empty(),
        SurfaceAlpha::Opaque,
        color_space,
    )
    .unwrap()
    .format
}

#[test]
fn gamma_surface_drops_srgb_and_keeps_the_channel_layout() {
    for (srgb, unorm) in [
        (TextureFormat::Bgra8UnormSrgb, TextureFormat::Bgra8Unorm),
        (TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm),
    ] {
        let offered = [unorm, srgb, TextureFormat::Rgba16Float];

        assert_eq!(configured_format(&offered, ColorSpace::Gamma), unorm);
        assert_eq!(configured_format(&offered, ColorSpace::Linear), srgb);
    }
}

#[test]
fn gamma_surface_stays_srgb_without_a_format_of_the_same_layout() {
    let offered = [TextureFormat::Bgra8UnormSrgb, TextureFormat::Rgba8Unorm];

    assert_eq!(
        configured_format(&offered, ColorSpace::Gamma),
        TextureFormat::Bgra8UnormSrgb
    );
}

#[test]
fn surface_without_srgb_takes_its_first_format_in_either_color_space() {
    let offered = [TextureFormat::Bgra8Unorm, TextureFormat::Rgba16Float];

    for color_space in [ColorSpace::Linear, ColorSpace::Gamma] {
        assert_eq!(
            configured_format(&offered, color_space),
            TextureFormat::Bgra8Unorm
        );
    }
}

#[test]
fn a_surface_widens_its_usage_only_to_what_it_supports() {
    let configured = TextureUsages::RENDER_ATTACHMENT;
    let supported = TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC;

    assert_eq!(
        widened_usage(configured, supported, TextureUsages::COPY_SRC).unwrap(),
        Some(supported)
    );
    assert_eq!(
        widened_usage(supported, supported, TextureUsages::COPY_SRC).unwrap(),
        None,
        "a surface that already carries the usage keeps its configuration"
    );
    assert!(matches!(
        widened_usage(configured, configured, TextureUsages::COPY_SRC),
        Err(GpuError::UnsupportedSurfaceFormat(_))
    ));
}
