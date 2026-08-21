use super::*;

#[test]
fn scaled_extent_applies_render_scale() {
    let settings = RenderTargetSettings {
        render_scale: 0.5,
        ..Default::default()
    };
    assert_eq!(settings.scaled_extent(1920, 1080), (960, 540));
}

#[test]
fn scaled_extent_clamps_to_one_pixel() {
    let settings = RenderTargetSettings {
        render_scale: 0.01,
        ..Default::default()
    };
    assert_eq!(settings.scaled_extent(1, 1), (1, 1));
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
