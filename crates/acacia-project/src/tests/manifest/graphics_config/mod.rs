use acacia_core::{DevicePreference, SoftwareAdapterPolicy};

use super::*;

#[test]
fn defaults_adapter_selection_to_auto_without_software_fallback() {
    let section = GraphicsSection::default();
    assert_eq!(section.device_preference, DevicePreference::Auto);
    assert_eq!(section.software_adapter, SoftwareAdapterPolicy::Forbid);
}
