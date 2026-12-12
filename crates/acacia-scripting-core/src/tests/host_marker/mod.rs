use super::*;

#[test]
fn main_program_marker_returns_the_v1_abi() {
    assert_eq!(acacia_ffi_main_program_marker(), ACACIA_FFI_ABI_VERSION);
}
