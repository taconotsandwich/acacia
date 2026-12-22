#[test]
fn retains_the_network_abi() {
    super::RETAIN_NET_EXPORTS();
    assert_eq!(
        acacia_net_ffi::acacia_net_authenticated_abi(),
        acacia_net_ffi::AUTHENTICATED_ABI
    );
}
