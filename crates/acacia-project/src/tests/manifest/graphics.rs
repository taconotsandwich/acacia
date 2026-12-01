use super::*;

#[test]
fn graphics_section_configures_adapter_selection() {
    let manifest = parse_test_manifest(
        r#"
[engine]
version = "0.1.0"

[graphics]
device_preference = "efficiency"
software_adapter = "require"

"#,
    );
    assert_eq!(
        manifest.graphics.device_preference,
        acacia_core::DevicePreference::Efficiency
    );
    assert_eq!(
        manifest.graphics.software_adapter,
        acacia_core::SoftwareAdapterPolicy::Require
    );
}
