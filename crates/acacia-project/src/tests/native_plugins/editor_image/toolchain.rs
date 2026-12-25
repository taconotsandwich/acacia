use super::*;
use crate::toolchain_test_support::check;
#[test]
fn editor_image_uses_engine_toolchain() {
    check(|root| command(&root.join("../generated"), root, ["build"]).unwrap());
}
