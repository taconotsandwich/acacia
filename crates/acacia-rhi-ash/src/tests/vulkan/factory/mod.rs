use acacia_rhi::{BackendId, RhiBackendFactory};

use super::AshBackendFactory;

#[test]
fn factory_identity_does_not_require_a_vulkan_loader() {
    assert_eq!(AshBackendFactory::new().backend_id(), BackendId::VULKAN);
}
