use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn an_error_leaves_its_detail_without_the_variants_prefix() {
    for (error, status, detail) in [
        (NetError::IO("disk".into()), net_status::IO, "disk"),
        (NetError::Codec("byte 3".into()), net_status::Codec, "byte 3"),
        (
            NetError::AuthRejected("expired".into()),
            net_status::AuthRejected,
            "expired",
        ),
        (NetError::Transport("refused".into()), net_status::Transport, "refused"),
    ] {
        assert_eq!(map_net_error(error), status);
        assert_eq!(peek_last_error(), detail);
    }
    assert_eq!(map_net_error(NetError::NotConnected), net_status::NotConnected);
    assert_eq!(peek_last_error(), NetError::NotConnected.to_string());
}
