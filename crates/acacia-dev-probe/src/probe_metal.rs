use super::{Failure, HostGpu};
use objc2_foundation::NSArray;
use objc2_metal::{MTLArgumentBuffersTier, MTLCopyAllDevices, MTLDevice};
pub(super) fn probe(adapter: &str) -> Result<HostGpu, Failure> {
    if adapter == "software" {
        return Err(Failure::new(
            "adapter-unavailable",
            "Metal has no software adapter",
        ));
    }
    let devices = MTLCopyAllDevices();
    for device in NSArray::iter(&devices) {
        if device.newCommandQueue().is_none() {
            continue;
        }
        let bindless = device.argumentBuffersSupport() == MTLArgumentBuffersTier::Tier2;
        return Ok(HostGpu {
            name: device.name().to_string(),
            driver: "unknown".into(),
            class: if device.isLowPower() {
                "Integrated"
            } else {
                "Discrete"
            },
            backend: "Metal",
            bindless,
            // Tier 2 guarantees more than the 64 textures required by this gate.
            arrays: if bindless { 64 } else { 0 },
        });
    }
    Err(Failure::new(
        "adapter-unavailable",
        "no Metal graphics adapter",
    ))
}
