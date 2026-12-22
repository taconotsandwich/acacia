use crate::engine::depth_override_from_raw;
use crate::{GizmoConfig, GizmoConfigStore, GizmoDepthMode, GizmoGroup, GizmoGroupStyleError};

#[test]
fn gizmo_config_switches_gizmos_and_groups() {
    let mut config = GizmoConfig::default();
    assert!(config.is_enabled());
    assert!(config.is_group_enabled(GizmoGroup::PHYSICS));

    config.set_enabled(false);
    assert!(!config.is_enabled());
    assert!(!GizmoConfigStore::of(&config).is_enabled());
    config.set_enabled(true);
    assert!(config.is_enabled());

    config.set_group_enabled(GizmoGroup::PHYSICS, false);
    assert!(!config.is_group_enabled(GizmoGroup::PHYSICS));
    assert!(config.is_group_enabled(GizmoGroup::AUDIO), "other groups stay on");
    assert!(!GizmoConfigStore::of(&config).group(GizmoGroup::PHYSICS).enabled);
    config.set_group_enabled(GizmoGroup::PHYSICS, true);
    assert!(config.is_group_enabled(GizmoGroup::PHYSICS));
}

#[test]
fn gizmo_config_sets_a_valid_group_style() {
    let mut config = GizmoConfig::default();
    config
        .set_group_style(GizmoGroup::NAVIGATION, 2.0, 0.5, Some(GizmoDepthMode::Occluded(0.25)))
        .expect("a valid style");
    let navigation = GizmoConfigStore::of(&config).group(GizmoGroup::NAVIGATION);
    assert_eq!(navigation.line_width_scale, 2.0);
    assert_eq!(navigation.opacity, 0.5);
    assert_eq!(navigation.depth_override, Some(GizmoDepthMode::Occluded(0.25)));

    config
        .set_group_style(GizmoGroup::NAVIGATION, 1.0, 1.0, None)
        .expect("clearing the override");
    let navigation = GizmoConfigStore::of(&config).group(GizmoGroup::NAVIGATION);
    assert_eq!(navigation.depth_override, None);
    assert_eq!(navigation.opacity, 1.0);

    config
        .set_group_style(GizmoGroup::AUDIO, 0.5, 0.0, Some(GizmoDepthMode::Occluded(1.0)))
        .expect("the edges of the ranges are valid");
    let audio = GizmoConfigStore::of(&config).group(GizmoGroup::AUDIO);
    assert_eq!(audio.opacity, 0.0);
    assert_eq!(audio.depth_override, Some(GizmoDepthMode::Occluded(1.0)));
}

#[test]
fn gizmo_config_refuses_an_invalid_group_style_and_keeps_the_old_one() {
    let mut config = GizmoConfig::default();
    let cases = [
        (0.0, 1.0, None, GizmoGroupStyleError::InvalidLineWidthScale),
        (-1.0, 1.0, None, GizmoGroupStyleError::InvalidLineWidthScale),
        (f32::NAN, 1.0, None, GizmoGroupStyleError::InvalidLineWidthScale),
        (f32::INFINITY, 1.0, None, GizmoGroupStyleError::InvalidLineWidthScale),
        (1.0, 1.5, None, GizmoGroupStyleError::InvalidOpacity),
        (1.0, -0.1, None, GizmoGroupStyleError::InvalidOpacity),
        (1.0, f32::NAN, None, GizmoGroupStyleError::InvalidOpacity),
        (
            1.0,
            1.0,
            Some(GizmoDepthMode::Occluded(1.5)),
            GizmoGroupStyleError::InvalidDepthTagOrAlpha,
        ),
        (
            1.0,
            1.0,
            Some(GizmoDepthMode::Occluded(-0.5)),
            GizmoGroupStyleError::InvalidDepthTagOrAlpha,
        ),
        (
            1.0,
            1.0,
            Some(GizmoDepthMode::Occluded(f32::NAN)),
            GizmoGroupStyleError::InvalidDepthTagOrAlpha,
        ),
    ];
    for (line_width_scale, opacity, depth_override, error) in cases {
        assert_eq!(
            config.set_group_style(GizmoGroup::PHYSICS, line_width_scale, opacity, depth_override),
            Err(error),
            "{line_width_scale} {opacity} {depth_override:?}"
        );
    }
    assert_eq!(config, GizmoConfig::default(), "a refused style changes nothing");
}

#[test]
fn raw_depth_overrides_decode_or_name_what_is_wrong() {
    assert_eq!(depth_override_from_raw(-1, 0.0), Ok(None));
    assert_eq!(depth_override_from_raw(0, 0.0), Ok(Some(GizmoDepthMode::DepthTested)));
    assert_eq!(
        depth_override_from_raw(1, 0.25),
        Ok(Some(GizmoDepthMode::Occluded(0.25)))
    );
    assert_eq!(depth_override_from_raw(1, 4.0), Ok(Some(GizmoDepthMode::Occluded(1.0))));
    assert_eq!(depth_override_from_raw(2, 0.0), Ok(Some(GizmoDepthMode::Overlay)));
    assert_eq!(
        depth_override_from_raw(-2, 0.0),
        Err(GizmoGroupStyleError::InvalidDepthOverride)
    );
    assert_eq!(
        depth_override_from_raw(256, 0.0),
        Err(GizmoGroupStyleError::DepthOverrideOutOfRange)
    );
    assert_eq!(
        depth_override_from_raw(3, 0.0),
        Err(GizmoGroupStyleError::InvalidDepthTagOrAlpha)
    );
    assert_eq!(
        depth_override_from_raw(1, -0.5),
        Err(GizmoGroupStyleError::InvalidDepthTagOrAlpha)
    );
}
