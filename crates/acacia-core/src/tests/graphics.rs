use super::*;

#[test]
fn each_target_os_links_its_native_backend() {
    assert_eq!(ShaderBackend::native_for_target_os("macos"), ShaderBackend::Metal);
    assert_eq!(ShaderBackend::native_for_target_os("linux"), ShaderBackend::Ash);
    assert_eq!(ShaderBackend::native_for_target_os("windows"), ShaderBackend::Ash);
    assert_eq!(ShaderBackend::native_for_target_os("ios"), ShaderBackend::Wgpu);
    assert_eq!(ShaderBackend::native_for_target_os("unknown"), ShaderBackend::Wgpu);
}

#[test]
fn tools_link_wgpu_beside_the_native_backend() {
    assert_eq!(
        ShaderBackend::tool_backends_for_target_os("macos"),
        [ShaderBackend::Metal, ShaderBackend::Wgpu]
    );
    assert_eq!(
        ShaderBackend::tool_backends_for_target_os("linux"),
        [ShaderBackend::Ash, ShaderBackend::Wgpu]
    );
    assert_eq!(
        ShaderBackend::tool_backends_for_target_os("android"),
        [ShaderBackend::Wgpu]
    );
}

#[test]
fn texture_sampling_modes_decode_their_tags() {
    assert_eq!(FilterMode::from_u8(0), Some(FilterMode::Nearest));
    assert_eq!(FilterMode::from_u8(1), Some(FilterMode::Linear));
    assert_eq!(FilterMode::from_u8(2), None);
    assert_eq!(TextureWrapMode::from_u8(0), Some(TextureWrapMode::Repeat));
    assert_eq!(TextureWrapMode::from_u8(1), Some(TextureWrapMode::Clamp));
    assert_eq!(TextureWrapMode::from_u8(2), Some(TextureWrapMode::Mirror));
    assert_eq!(TextureWrapMode::from_u8(3), None);
}

#[test]
fn shadow_casting_mode_wire_tags_names_and_predicates_match() {
    assert_eq!(ShadowCastingMode::default(), ShadowCastingMode::On);
    assert_eq!(
        ShadowCastingMode::ALL,
        [
            ShadowCastingMode::On,
            ShadowCastingMode::Off,
            ShadowCastingMode::TwoSided,
            ShadowCastingMode::ShadowsOnly,
        ]
    );
    for (tag, mode) in ShadowCastingMode::ALL.iter().copied().enumerate() {
        assert_eq!(mode as u8, tag as u8);
        assert_eq!(ShadowCastingMode::from_u8(tag as u8), Some(mode));
        assert_eq!(ShadowCastingMode::from_name(mode.name()), Some(mode));
    }
    assert_eq!(ShadowCastingMode::from_u8(4), None);
    assert_eq!(ShadowCastingMode::from_name("Unknown"), None);
    assert!(!ShadowCastingMode::Off.casts_shadows());
    assert!(ShadowCastingMode::Off.draws_in_scene());
    assert!(!ShadowCastingMode::Off.is_two_sided());
    assert!(ShadowCastingMode::On.casts_shadows());
    assert!(ShadowCastingMode::On.draws_in_scene());
    assert!(!ShadowCastingMode::On.is_two_sided());
    assert!(ShadowCastingMode::TwoSided.casts_shadows());
    assert!(ShadowCastingMode::TwoSided.draws_in_scene());
    assert!(ShadowCastingMode::TwoSided.is_two_sided());
    assert!(ShadowCastingMode::ShadowsOnly.casts_shadows());
    assert!(!ShadowCastingMode::ShadowsOnly.draws_in_scene());
    assert!(!ShadowCastingMode::ShadowsOnly.is_two_sided());
}
