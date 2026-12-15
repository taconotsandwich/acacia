use crate::types::{FfiLight2D, FfiLightType2D};
use std::mem;

#[test]
fn ffi_light2d_size_align() {
    assert_eq!(mem::size_of::<FfiLight2D>(), 36);
    assert_eq!(mem::align_of::<FfiLight2D>(), 4);
}

#[test]
fn ffi_light2d_type_discriminants() {
    assert_eq!(FfiLightType2D::POINT, FfiLightType2D(0));
    assert_eq!(FfiLightType2D::DIRECTIONAL, FfiLightType2D(1));
    assert_eq!(FfiLightType2D::AMBIENT, FfiLightType2D(2));
}
