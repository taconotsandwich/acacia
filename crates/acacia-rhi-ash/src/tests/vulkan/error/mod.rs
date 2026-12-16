use super::*;

#[test]
fn vulkan_errors_keep_exhaustion_loss_and_shader_rejection_distinct() {
    assert!(matches!(
        resource_error("allocate", vk::Result::ERROR_OUT_OF_POOL_MEMORY),
        RhiError::ResourceExhausted { .. }
    ));
    assert!(matches!(
        backend_error("submit", vk::Result::ERROR_DEVICE_LOST),
        RhiError::DeviceLost { .. }
    ));
    let RhiError::ShaderRejected(source) = shader_error("compile", vk::Result::ERROR_INVALID_SHADER_NV) else {
        panic!("expected ShaderRejected");
    };
    assert!(matches!(
        source.downcast_ref::<AshShaderError>(),
        Some(AshShaderError::DriverRejected {
            operation: "compile",
            result: vk::Result::ERROR_INVALID_SHADER_NV,
        })
    ));
}
