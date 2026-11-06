use std::net::SocketAddr;
pub(super) use std::time::Duration;

pub(super) use acacia_app::App;
pub(super) use acacia_net::core::plugin::TransportChoice;
pub(super) use acacia_net::{
    NetError, NetInbox, NetPlugin, NetworkSession, Sender, SessionRole, SessionState,
    TransportConfig,
    core::channel::ChannelKind,
    core::transport::loopback::{LoopbackFabric, LoopbackFaults},
};

pub(super) fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}
