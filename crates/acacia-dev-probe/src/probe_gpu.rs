use super::*;
use acacia_gpu::{GraphicsCapabilities, GraphicsFeatures};

pub(super) fn report_adapter(device: &GpuDevice) {
    let info = device.adapter_info();
    eprintln!(
        "{}",
        gpu_adapter_line(
            &device.backend().name,
            &info.name,
            info.driver.as_deref(),
            info.device_class
        )
    );
}

pub(super) fn probe_gpu_adapter(
    adapter: &str,
    mut config: GraphicsConfig,
) -> Result<GpuDevice, GpuProbeFailure> {
    let expected = match adapter {
        "hardware" => SoftwareAdapterPolicy::Forbid,
        "software" => SoftwareAdapterPolicy::Require,
        "any" => SoftwareAdapterPolicy::Allow,
        _ => unreachable!("validated GPU adapter policy"),
    };
    config.adapter.software = expected;
    GpuDevice::new_with_config(&config)
        .and_then(|device| {
            let selected = device.adapter_info().device_class;
            if expected.admits(selected) {
                Ok(device)
            } else {
                Err(GpuError::Command(format!(
                    "required {adapter} adapter, selected '{}' with class {selected:?}",
                    device.adapter_info().name
                )))
            }
        })
        .map_err(GpuProbeFailure::from)
}

pub(super) fn bindless_preflight(
    result: Result<GpuDevice, GpuProbeFailure>,
) -> CapabilityPreflight {
    match result {
        Ok(device) => {
            report_adapter(&device);
            bindless_capabilities(device.capabilities())
        }
        Err(failure) => classify_gpu_adapter(Err(failure)),
    }
}

fn bindless_capabilities(capabilities: &GraphicsCapabilities) -> CapabilityPreflight {
    let required = GraphicsFeatures::TEXTURE_BINDING_ARRAY
        | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
        | GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY;
    let count = acacia_gpu::BINDLESS_TEXTURE_ARRAY_SIZE;
    let arrays = capabilities
        .limits
        .max_binding_array_sampled_image_elements_per_shader_stage;
    let textures = capabilities.limits.max_sampled_textures_per_shader_stage;
    if capabilities.features.contains(required) && arrays >= count && textures >= count {
        CapabilityPreflight::Ready
    } else {
        CapabilityPreflight::Unavailable(format!(
            "gpu-bindless-textures requires {count} textures and binding-array elements per stage; \
             adapter exposes textures={textures}, binding-array elements={arrays}, \
             missing features={:?}",
            required & !capabilities.features
        ))
    }
}

#[cfg(test)]
#[path = "tests/probe/gpu_bindless.rs"]
mod tests;
