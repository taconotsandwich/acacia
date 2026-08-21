use super::*;

#[test]
fn defaults_adapter_selection_to_auto_without_software_fallback() {
    let section = GraphicsSection::default();
    assert_eq!(section.device_preference, GraphicsDevicePreference::Auto);
    assert_eq!(
        section.software_adapter,
        GraphicsSoftwareAdapterPolicy::Forbid
    );
}
