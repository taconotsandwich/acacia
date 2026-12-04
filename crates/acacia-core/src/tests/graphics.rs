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
