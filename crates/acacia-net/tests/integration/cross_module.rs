//! Tests of the networking modules working together.
//!
//! - `interest`: relevancy decides which clients receive an entity's script state.
//! - `composition`: typed replication sends the value that authority validation left behind.
//! - `validation`: script replication does the same for the state of a Rust script.
//! - `disconnect`: every module drops its state for a client that left.

use acacia_core::Entity;
use acacia_net::authority::{AuthorityPlugin, NetworkOwner};
use acacia_net::interest::{InterestConfig, InterestPlugin, InterestTracker, NetworkInterest, NetworkVisibility};
use glam::Vec3;

use crate::script_support::session::ScriptSession;

mod composition;
mod disconnect;
mod interest;
mod validation;

/// The health of the client's replica, if it has one.
fn replicated_health(session: &ScriptSession, entity: Entity) -> Option<i32> {
    session
        .replica(entity)
        .map(|replica| session.client.read(replica).health)
}
