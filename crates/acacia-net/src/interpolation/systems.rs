//! The two interpolation systems and their named set marker.
//!
//! ## Systems
//!
//! - [`net_interp_ingest`] (Update, set `net_interp`): drains the
//!   client's `Res<NetInbox<ReplicationMessage>>`, consumes each
//!   `DeltaEntry` whose wire id is registered as
//!   [`Interpolated`](crate::interpolation::Interpolated), and pushes
//!   the value into the per-type [`SnapshotBuffer<T>`]. Full entries are
//!   decoded from the payload; delta entries are copied from the component
//!   state already applied by replication.
//!
//! - [`net_interp_apply`] (Update, set `net_interp`, after ingest):
//!   in standalone interpolation mode, walks every registered interpolated
//!   type and writes the smoothed value onto each buffered entity's component
//!   slot. When `ReplicationPlugin::client` is installed, replication owns the
//!   live component and interpolation only maintains snapshot buffers.
//!
//! Both run as exclusive systems on `&mut World`.
//!
//! ## Inbox semantic (W6 INTEGRATION NOTE)
//!
//! `Res<NetInbox<ReplicationMessage>>` is a single-consumer drain
//! (see `core/message.rs::NetInbox`). Two systems want it: the
//! replication client's `net_apply_client` and the interpolation
//! ingest. W6 resolved this collision with explicit fan-out (Option
//! (b) in the integration prompt; see
//! `replication/applied.rs::ReplicationApplied` for the rationale):
//!
//! 1. **When `ReplicationPlugin::client` is installed** it owns the
//!    inbox and re-publishes every applied message into
//!    `Res<ReplicationApplied>`. The interpolation ingest reads from
//!    `ReplicationApplied` (read-only) and does **not** touch the
//!    inbox. The replication apply pass runs in `Update` *before*
//!    the interpolation ingest because the plugins declare
//!    `net_sync -> net_interp`.
//!
//! 2. **When only `InterpolationPlugin` is installed** (no replication
//!    client; standalone interpolation), it drains
//!    `NetInbox<ReplicationMessage>` directly.
//!
//! Test coverage: `tests/integration.rs::replication_plus_interpolation_*`
//! exercises both paths.
//!
//! Ingest and apply share the same set; insertion order within the set is
//! preserved, so ingest runs before apply.

mod pipeline;
mod standalone;

use acacia_ecs::{Phase, ResMut};

use crate::interpolation::config::RenderClock;

/// Spec-named system set for the interpolation pass. Lives in `Update`.
pub const NET_INTERP_SET: &str = "net_interp";

pub use pipeline::{net_interp_apply, net_interp_handle_disconnect, net_interp_ingest};

// ---------------------------------------------------------------------------
// Marker-set registration helper.
// ---------------------------------------------------------------------------

/// Marker system for the `net_interp` named set inside `Update`.
fn net_interp_marker(_: ResMut<RenderClock>) {}

pub(crate) fn register_net_interp_marker(app: &mut acacia_app::App) {
    app.schedule
        .add_system_to_set(Phase::Update, NET_INTERP_SET, net_interp_marker);
}

#[cfg(test)]
mod tests;
