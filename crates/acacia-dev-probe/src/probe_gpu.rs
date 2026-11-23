use super::{CapabilityPreflight, classify_gpu_adapter, gpu_adapter_line};

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[path = "probe_vulkan.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "probe_metal.rs"]
mod platform;

#[derive(Clone, Debug)]
pub(super) struct Failure {
    pub class: &'static str,
    pub message: String,
}
impl Failure {
    pub fn new(class: &'static str, message: impl ToString) -> Self {
        Self {
            class,
            message: message.to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct HostGpu {
    pub name: String,
    pub driver: String,
    pub class: &'static str,
    pub backend: &'static str,
    pub bindless: bool,
    pub arrays: u32,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub av1: Result<bool, Failure>,
}

pub(super) fn report_adapter(device: &HostGpu) {
    eprintln!(
        "{}",
        gpu_adapter_line(
            device.backend,
            &device.name,
            Some(&device.driver),
            device.class
        )
    );
}
pub(super) fn probe_gpu_adapter(adapter: &str) -> Result<HostGpu, Failure> {
    platform::probe(adapter)
}
pub(super) fn bindless_preflight(result: Result<HostGpu, Failure>) -> CapabilityPreflight {
    match result {
        Ok(device) => {
            report_adapter(&device);
            if device.bindless && device.arrays >= 64 {
                CapabilityPreflight::Ready
            } else {
                CapabilityPreflight::Unavailable(format!(
                    "gpu-bindless-textures requires 64 sampled-image array elements per stage; adapter exposes sampled-image array elements={}, missing features={}",
                    device.arrays,
                    if device.bindless {
                        "{}"
                    } else {
                        "platform descriptor indexing"
                    }
                ))
            }
        }
        Err(failure) => classify_gpu_adapter(Err(failure)),
    }
}

#[cfg(test)]
#[path = "tests/probe/gpu_bindless.rs"]
mod tests;
