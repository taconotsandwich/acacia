use super::*;
use crate::toolchain_test_support::check;
#[test]
fn wasm_bindgen_install_uses_engine_toolchain() {
    check(|root| install_command(root, &root.join("../tools"), "0.2.0").unwrap());
}
