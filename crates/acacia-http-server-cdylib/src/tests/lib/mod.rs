#[test]
fn retains_the_http_abi() {
    super::RETAIN_HTTP_EXPORTS();
    assert_eq!(
        acacia_http_server_ffi::acacia_http_server_abi(),
        acacia_http_server_ffi::ACACIA_HTTP_SERVER_ABI
    );
}
