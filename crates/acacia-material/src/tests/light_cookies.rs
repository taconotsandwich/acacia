use super::*;

#[test]
fn cookie_uniform_layout_matches_wgsl_limits() {
    assert_eq!(std::mem::size_of::<GpuLightCookie>(), 64);
    assert_eq!(std::mem::size_of::<LightCookieTable>(), MAX_LIGHT_COOKIE_SLOTS * 64);
    assert!(
        std::mem::size_of::<LightCookieTable>() <= 16_384,
        "LightCookieTable must fit inside the 16 KiB minimum WebGPU uniform buffer limit"
    );
}

#[test]
fn empty_light_cookies_resource_reports_no_slots_or_buffers() {
    let cookies = LightCookies3D::new();
    assert!(cookies.atlas_view().is_none());
    assert!(cookies.table_buffer().is_none());
    assert_eq!(cookies.cookie_slot(Entity::new(0, 0)), LIGHT_PARAM_NONE);
    assert_eq!(cookies.ies_slot(Entity::new(0, 0)), LIGHT_PARAM_NONE);
    assert_eq!(cookies.atlas_stats().copy_count, 0);
}
