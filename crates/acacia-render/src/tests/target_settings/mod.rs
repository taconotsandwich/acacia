use super::*;
use crate::test_logs::logged;
use acacia_rhi::{TextureFormatCapabilities, TextureUsages};
use tracing::Level;

const X2: TextureFormatFeatures = TextureFormatFeatures::MULTISAMPLE_X2;
const X4: TextureFormatFeatures = TextureFormatFeatures::MULTISAMPLE_X4;
const X8: TextureFormatFeatures = TextureFormatFeatures::MULTISAMPLE_X8;

/// A device that draws each of `formats` with its features, and no other.
fn device_with(formats: &[(TextureFormat, TextureFormatFeatures)]) -> GraphicsCapabilities {
    GraphicsCapabilities {
        formats: formats
            .iter()
            .map(|&(format, features)| TextureFormatCapabilities {
                format,
                allowed_usages: TextureUsages::RENDER_ATTACHMENT,
                features,
            })
            .collect(),
        ..GraphicsCapabilities::webgpu()
    }
}

#[test]
fn a_sample_count_the_device_lacks_falls_to_the_highest_it_has() {
    assert_eq!(supported_sample_count(8, &[X2 | X4]), 4);
    assert_eq!(supported_sample_count(4, &[X2 | X4 | X8]), 4, "no higher than asked");
    assert_eq!(
        supported_sample_count(2, &[X4]),
        1,
        "no count it lacks below the asked one"
    );
}

#[test]
fn formats_that_differ_take_their_lowest_common_count() {
    assert_eq!(supported_sample_count(8, &[X2 | X4 | X8, X2 | X4, X2 | X4 | X8]), 4);
    assert_eq!(supported_sample_count(8, &[X2 | X4 | X8, X2]), 2);
    assert_eq!(supported_sample_count(8, &[X4, X2]), 1);
}

#[test]
fn one_sample_is_always_drawn() {
    assert_eq!(supported_sample_count(1, &[X2 | X4 | X8]), 1);
    assert_eq!(supported_sample_count(8, &[TextureFormatFeatures::empty()]), 1);
    let settings = RenderTargetSettings {
        sample_count: 8,
        ..Default::default()
    };
    assert_eq!(settings.supported_by(&device_with(&[]), &[]).sample_count, 1);
}

#[test]
fn the_sample_count_fits_the_hdr_ldr_and_depth_formats() {
    let settings = RenderTargetSettings {
        sample_count: 8,
        ..Default::default()
    };
    let formats = [
        TextureFormat::Rgba16Float,
        TextureFormat::Rgba8UnormSrgb,
        TextureFormat::Depth32Float,
    ];
    let full = X2 | X4 | X8;
    let device: Vec<_> = formats.into_iter().map(|format| (format, full)).collect();
    assert_eq!(settings.supported_by(&device_with(&device), &[]), settings);
    for lacking in formats {
        let device: Vec<_> = formats
            .into_iter()
            .map(|format| (format, if format == lacking { X2 | X4 } else { full }))
            .collect();
        let fitted = settings.supported_by(&device_with(&device), &[]);
        assert_eq!(fitted.sample_count, 4, "{lacking:?}");
        assert_eq!(
            RenderTargetSettings {
                sample_count: 8,
                ..fitted
            },
            settings,
            "only the count changes"
        );
    }
}

/// A device may draw integer targets with fewer samples than float ones, so
/// a count it has for every format of the settings can still be one the
/// G-buffer lacks.
#[test]
fn the_sample_count_fits_the_registered_formats() {
    let settings = RenderTargetSettings {
        sample_count: 8,
        ..Default::default()
    };
    let full = X2 | X4 | X8;
    let device = device_with(&[
        (settings.hdr_format, full),
        (settings.ldr_format, full),
        (settings.depth_format, full),
        (TextureFormat::Rg16Float, full),
        (TextureFormat::Rgba16Uint, X2 | X4),
    ]);
    let mut world = World::new();
    MultisampledTargetFormats::register(&mut world, [TextureFormat::Rg16Float]);
    let fitted = |world: &World| {
        let registered = world.resource::<MultisampledTargetFormats>();
        settings.supported_by(&device, registered.formats()).sample_count
    };
    assert_eq!(fitted(&world), 8);

    MultisampledTargetFormats::register(&mut world, [TextureFormat::Rg16Float, TextureFormat::Rgba16Uint]);
    assert_eq!(
        world.resource::<MultisampledTargetFormats>().formats(),
        [TextureFormat::Rg16Float, TextureFormat::Rgba16Uint],
        "each format once"
    );
    assert_eq!(fitted(&world), 4);

    MultisampledTargetFormats::register(&mut world, [TextureFormat::R8Uint]);
    assert_eq!(fitted(&world), 1, "a format the device has no samples for");
}

/// A device that draws the default render target formats with 2 and 4
/// samples, and not 8.
fn device_without_eight_samples() -> GraphicsCapabilities {
    let settings = RenderTargetSettings::default();
    device_with(&[settings.hdr_format, settings.ldr_format, settings.depth_format].map(|format| (format, X2 | X4)))
}

/// A game that moves its render scale every frame while it asks for a
/// sample count the device lacks is told once that the count is lowered.
#[test]
fn a_lowered_sample_count_is_logged_once_while_the_render_scale_moves() {
    let device = device_without_eight_samples();
    let output = Some((1920, 1080));
    let mut state = DeviceRenderTarget::default();
    let asked = |render_scale, hdr_format| RenderTargetSettings {
        render_scale,
        hdr_format,
        sample_count: 8,
        ..Default::default()
    };
    let warnings = logged(Level::WARN, || {
        for render_scale in [1.0, 0.75, 0.5, 1.25, 1.0] {
            let fitted = state.fit(
                asked(render_scale, TextureFormat::Rgba16Float),
                &device,
                &[],
                u32::MAX,
                output,
            );
            assert_eq!(fitted.sample_count, 4, "scale {render_scale}");
            assert_eq!(
                state.fit(fitted, &device, &[], u32::MAX, output),
                fitted,
                "the next frame draws as this one"
            );
        }
    });
    assert_eq!(warnings.len(), 1, "{warnings:?}");

    let warnings = logged(Level::WARN, || {
        let fitted = state.fit(asked(1.0, TextureFormat::Rgba32Float), &device, &[], u32::MAX, output);
        assert_eq!(fitted.sample_count, 1, "a format the device has no samples for");
    });
    assert_eq!(warnings.len(), 1, "another lowering is logged: {warnings:?}");
}

/// A render scale that the output takes past the device's widest texture
/// is logged when it starts to be lowered, and again only once it fitted in
/// between or the device's limit changed.
#[test]
fn a_render_scale_past_the_device_limit_is_logged_when_it_starts_to_be_lowered() {
    let device = device_without_eight_samples();
    let output = Some((1920, 1080));
    let mut state = DeviceRenderTarget::default();
    let mut fit = |render_scale, max_dimension| {
        let settings = RenderTargetSettings {
            render_scale,
            ..Default::default()
        };
        state.fit(settings, &device, &[], max_dimension, output);
    };
    let warnings = logged(Level::WARN, || {
        for render_scale in [10.0, 12.0, 9.0, 10.0] {
            fit(render_scale, 16_384);
        }
    });
    assert_eq!(warnings.len(), 1, "a scale that stays past the limit: {warnings:?}");

    let warnings = logged(Level::WARN, || {
        fit(2.0, 16_384);
        fit(10.0, 16_384);
        fit(11.0, 16_384);
    });
    assert_eq!(warnings.len(), 1, "past the limit again after it fitted: {warnings:?}");

    let warnings = logged(Level::WARN, || fit(11.0, 8_192));
    assert_eq!(warnings.len(), 1, "the device's limit changed: {warnings:?}");
}

#[test]
fn scaled_extent_applies_render_scale() {
    let settings = RenderTargetSettings {
        render_scale: 0.5,
        ..Default::default()
    };
    assert_eq!(settings.scaled_extent(1920, 1080, u32::MAX), (960, 540));
}

#[test]
fn scaled_extent_clamps_to_one_pixel() {
    let settings = RenderTargetSettings {
        render_scale: 0.01,
        ..Default::default()
    };
    assert_eq!(settings.scaled_extent(1, 1, u32::MAX), (1, 1));
    assert_eq!(settings.scaled_extent(1, 1, 0), (1, 1));
}

#[test]
fn a_scaled_extent_at_or_under_the_device_limit_is_drawn_as_scaled() {
    let settings = RenderTargetSettings {
        render_scale: 2.0,
        ..Default::default()
    };
    assert_eq!(settings.scaled_extent(1000, 500, 2000), (2000, 1000), "at the limit");
    assert_eq!(settings.scaled_extent(1000, 500, 4096), (2000, 1000), "under the limit");
}

#[test]
fn a_scaled_extent_over_the_device_limit_keeps_the_output_aspect() {
    let settings = RenderTargetSettings {
        render_scale: 10.0,
        ..Default::default()
    };
    assert_eq!(settings.scaled_extent(1920, 1080, 16_384), (16_384, 9_216));
    assert_eq!(settings.scaled_extent(1080, 1920, 16_384), (9_216, 16_384));
    assert_eq!(
        settings.scaled_extent(1000, 500, 1000),
        (1000, 500),
        "lowered to a scale of 1"
    );
    let square = RenderTargetSettings {
        render_scale: 4.0,
        ..Default::default()
    };
    assert_eq!(square.scaled_extent(4096, 4096, 8192), (8192, 8192));
}

#[test]
fn invalid_render_scale_is_rejected() {
    let settings = RenderTargetSettings {
        render_scale: f32::NAN,
        ..Default::default()
    };
    assert!(matches!(
        settings.validate(),
        Err(RenderTargetSettingsError::InvalidRenderScale { .. })
    ));
}

#[test]
fn default_sample_count_is_single_sampled() {
    assert_eq!(RenderTargetSettings::default().sample_count, 1);
}

#[test]
fn supported_sample_counts_are_returned() {
    for sample_count in [1, 2, 4, 8] {
        let settings = RenderTargetSettings {
            sample_count,
            ..Default::default()
        };
        assert_eq!(settings.sample_count(), sample_count);
    }
}

#[test]
fn invalid_sample_count_is_rejected() {
    let settings = RenderTargetSettings {
        sample_count: 3,
        ..Default::default()
    };
    assert_eq!(
        settings.validate(),
        Err(RenderTargetSettingsError::InvalidSampleCount { sample_count: 3 })
    );
}
