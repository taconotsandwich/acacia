//! Tests of the networking modules working together.
//!
//! - `interest`: relevancy decides which clients receive an entity's script state.
//! - `composition`: replication sends the value that authority validation left behind.
//! - `disconnect`: every module drops its state for a client that left.

use acacia_net::authority::{AuthorityPlugin, NetworkOwner};
use acacia_net::interest::{InterestConfig, InterestPlugin, InterestTracker, NetworkInterest, NetworkVisibility};
use glam::Vec3;

use crate::script_support::session::ScriptSession;

mod composition;
mod disconnect;
mod interest;
