use super::*;

#[test]
fn topology_is_not_reduced_to_two_kinds() {
    assert_eq!(
        device_class(MTLDeviceLocation::External, false, true),
        DeviceClass::External
    );
    assert_eq!(
        device_class(MTLDeviceLocation::Unspecified, false, false),
        DeviceClass::Other
    );
    assert_eq!(
        device_class(MTLDeviceLocation::BuiltIn, true, false),
        DeviceClass::Integrated
    );
    assert_eq!(
        device_class(MTLDeviceLocation::BuiltIn, false, false),
        DeviceClass::Discrete
    );
}
