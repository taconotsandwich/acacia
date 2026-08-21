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
    assert!(matches!(
        shader_error("compile", vk::Result::ERROR_INVALID_SHADER_NV),
        RhiError::ShaderRejected { .. }
    ));
}
