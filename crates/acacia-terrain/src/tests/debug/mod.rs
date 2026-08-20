use super::*;

#[test]
fn default_has_overlay_off() {
    let settings = TerrainDebugSettings::default();
    assert!(!settings.lod_overlay);
}

#[test]
fn lod_overlay_enabled_sets_flag_on() {
    let settings = TerrainDebugSettings::lod_overlay_enabled();
    assert!(settings.lod_overlay);
}

#[test]
fn render_settings_default_matches_spec() {
    // Spec §5 / §11: triplanar off, threshold 0.5, sharpness 4.0,
    // debug overlay off. These values must stay in sync with the
    // hardcoded fallbacks in `render::draw_terrain_passes` for
    // the case where the resource is somehow absent.
    let settings = TerrainRenderSettings::default();
    assert!(!settings.enable_triplanar);
    assert_eq!(settings.triplanar_threshold, 0.5);
    assert_eq!(settings.triplanar_sharpness, 4.0);
    assert!(!settings.debug_lod_overlay);
}
