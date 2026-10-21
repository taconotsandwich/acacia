use super::*;
use crate::toolchain_test_support::{check, plugin};
#[test]
fn runtime_plugin_uses_engine_toolchain() {
    check(|root| plugin_command(root.parent().unwrap(), &plugin(root)).unwrap());
}
