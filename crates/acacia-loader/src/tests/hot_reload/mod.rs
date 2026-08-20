
use super::*;

#[test]
fn hot_reload_request_creation() {
    let req = HotReloadRequest {
        asset_id: AssetId::new(),
        new_bytes: b"new data".to_vec(),
    };
    assert!(!req.new_bytes.is_empty());
}
