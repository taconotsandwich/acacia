//! Spatial-grid interest management (W4).
//!
//! This module implements per-client network relevancy: determining *which*
//! entities each connected client should receive updates for, and generating
//! spawn/despawn notifications when that set changes.
//!
//! # Overview
//!
//! ```text
//! ┌──────────────────────────────────────────────────────────────────┐
//! │ Every LateUpdate tick (net_interest system set):                  │
//! │                                                                    │
//! │  1. For each connected client:                                     │
//! │     a. Issue a spatial radius query around the client's view       │
//! │        origin.                                                      │
//! │     b. For each candidate entity, evaluate NetworkVisibility.       │
//! │     c. Diff against the previous relevancy set:                    │
//! │        - Entered → enqueue SpawnMessage                            │
//! │        - Left    → enqueue DespawnMessage                          │
//! │                                                                    │
//! │  2. The replication module drains spawn_queue / despawn_queue and  │
//! │     attaches serialized component state to SpawnMessage payloads.  │
//! └──────────────────────────────────────────────────────────────────┘
//! ```
//!
//! # Quick start
//!
//! ```rust,ignore
//! use acacia_net::interest::{InterestConfig, InterestPlugin, InterestTracker};
//! use acacia_net::interest::visibility::NetworkVisibility;
//!
//! let config = InterestConfig::new(200.0).with_cell_size(50.0);
//! let tracker = InterestTracker::new(config);
//! app.add_plugin(InterestPlugin::new(tracker));
//!
//! // In a system:
//! fn setup(mut tracker: ResMut<InterestTracker>) {
//!     tracker.add_client(conn_id);
//!     tracker.set_view_origin(conn_id, player_pos);
//!     tracker.track_entity(entity, entity_pos);
//! }
//! ```
//!
//! # System ordering
//!
//! The interest module registers the `"net_interest"` system set in
//! `LateUpdate` **before** `"net_sync"`:
//!
//! ```text
//! LateUpdate:  [net_interest] → [net_sync] → [net_flush]
//! ```
//!
//! # Spawn/despawn payload contract
//!
//! In W4, `SpawnMessage::payload` is an empty `Vec<u8>`. The sibling
//! replication module will populate it with serialized component state once
//! `ReplicatedState::dump(entity, world) -> Vec<u8>` is stabilised (W5).

pub mod grid;
pub mod plugin;
pub(crate) mod script;
pub mod tracker;
pub mod visibility;

pub use script::NetworkInterest;

pub use plugin::InterestPlugin;
pub use tracker::{
    DespawnMessage, InterestConfig, InterestError, InterestRules, InterestTracker, InterestUpdatePlan,
    ResolvedInterestUpdate, SpawnMessage,
};
pub use visibility::{InterestVisibility, NetworkVisibility, TeamId};
