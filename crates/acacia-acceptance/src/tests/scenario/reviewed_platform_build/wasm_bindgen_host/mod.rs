
use super::*;

#[test]
fn workspace_lock_binds_the_reviewed_wasm_bindgen_version() {
    require_locked_workspace_version().unwrap();
}
