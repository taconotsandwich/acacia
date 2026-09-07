#![forbid(unsafe_code)]

use acacia_script_rs::{data, NativeDataRegistry, NativeScriptRegistry};

#[data]
#[derive(Default)]
struct OnlyData {}

#[test]
fn linked_data_registers_without_any_script_types() {
    let mut scripts = NativeScriptRegistry::new();
    let mut data = NativeDataRegistry::new();
    scripts.register_linked(None).unwrap();
    data.register_linked().unwrap();
    assert!(scripts.is_empty());
    assert_eq!(data.len(), 1);
    assert_eq!(
        data.iter().next().unwrap().name().as_str(),
        "data_only::OnlyData"
    );
}
