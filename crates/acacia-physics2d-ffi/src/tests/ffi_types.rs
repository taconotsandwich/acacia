use crate::ffi_types::FfiBodyType2D;
use std::mem;

#[test]
fn ffi_body_type_sizes() {
    assert_eq!(mem::size_of::<FfiBodyType2D>(), 1);
}
