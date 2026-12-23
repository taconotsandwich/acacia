//! Spatial-grid interest management: which entities each connected client
//! receives updates for.
//!
//! Every `LateUpdate`, for each registered client, the tracker queries the
//! spatial grid around the client's view origin, evaluates the visibility rule
//! of every candidate, and stores the result as the client's relevancy set.
//! Script replication reads that set: an entity that enters it is spawned on
//! the client, and one that leaves it is despawned there.
//!
//! # Quick start
//!
//! ```rust,ignore
//! use acacia_net::interest::{InterestConfig, InterestPlugin, InterestTracker};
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

pub mod grid;
pub mod plugin;
pub(crate) mod script;
pub mod tracker;
pub mod visibility;

pub use script::NetworkInterest;

pub use plugin::InterestPlugin;
pub use tracker::{
    InterestConfig, InterestError, InterestRules, InterestTracker, InterestUpdatePlan, ResolvedInterestUpdate,
};
pub use visibility::{InterestVisibility, NetworkVisibility, TeamId};
