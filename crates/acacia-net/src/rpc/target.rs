use crate::core::net::ConnectionId;

/// The peers a client RPC goes to.
///
/// Whatever the target, a call reaches only peers whose session is ready and that can observe the
/// entity it is sent on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RpcTarget {
    /// Every peer.
    All,
    /// The peer that owns the entity.
    Owner,
    /// Every peer except the one that owns the entity.
    Others,
    /// One peer, whether or not it owns the entity.
    Single(ConnectionId),
    /// The peers whose interest set holds the entity. Without interest management there are none.
    Observers,
}
