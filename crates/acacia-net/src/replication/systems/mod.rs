//! Server-side synchronization and client-side application systems.

mod client;
mod client_apply;
mod server;
mod server_identity;
mod server_removal;
mod server_send;
mod state;
pub(crate) mod validation;

use acacia_ecs::{Phase, ResMut};

use crate::core::net::NetworkSession;

pub use client::net_recv_disconnect;
pub(crate) use client::{net_apply_client, net_recv_acks, net_recv_disconnect_client, net_send_acks};
pub(crate) use server::net_sync_server;
pub(crate) use state::ReplicationRemovals;
pub use state::{ReplicationBudgets, ReplicationChangeReader, ReplicationState};

// ---------------------------------------------------------------------------
// Marker system registration helpers
// ---------------------------------------------------------------------------

/// Register the spec-named "net_sync" system set inside `LateUpdate`. The
/// marker function has no body; it lets regular systems observe the same
/// ordering graph as the exclusive replication systems.
pub(crate) fn register_net_sync_marker(app: &mut acacia_app::App) {
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_sync", net_sync_marker);
    app.schedule
        .configure_set_order(Phase::LateUpdate, "net_sync", "net_flush");
}

fn net_sync_marker(_: ResMut<NetworkSession>) {}

#[cfg(test)]
#[path = "../../tests/replication/systems/mod.rs"]
mod tests;
