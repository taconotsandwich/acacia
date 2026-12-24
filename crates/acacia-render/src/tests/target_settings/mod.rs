use super::*;
use acacia_rhi::{TextureFormatCapabilities, TextureUsages};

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
    assert_eq!(settings.supported_by(&device_with(&[])).sample_count, 1);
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
    assert_eq!(settings.supported_by(&device_with(&device)), settings);
    for lacking in formats {
        let device: Vec<_> = formats
            .into_iter()
            .map(|format| (format, if format == lacking { X2 | X4 } else { full }))
            .collect();
        let fitted = settings.supported_by(&device_with(&device));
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
