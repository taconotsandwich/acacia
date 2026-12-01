use acacia_scripting_core::FfiBodyType;
use std::mem;

#[test]
fn ffi_body_type_sizes() {
    assert_eq!(mem::size_of::<FfiBodyType>(), 1);
}
