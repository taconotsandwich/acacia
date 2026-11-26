#[test]
fn retains_the_http_abi() {
    super::RETAIN_HTTP_EXPORTS();
    assert_eq!(
        acacia_http_ffi::acacia_http_abi_v1(),
        acacia_http_ffi::ACACIA_HTTP_ABI_V1
    );
}
