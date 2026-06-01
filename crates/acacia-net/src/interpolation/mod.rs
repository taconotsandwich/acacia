//! Snapshot interpolation for remote entities.
//!
//! Spec: the design notes §`interpolation/` (lines 567-579).
//!
//! ## What this module does
//!
//! On the **client**, replicated components rarely arrive every frame.
//! Without smoothing, remote entities visibly hop between server ticks.
//! This module buffers the two most recent snapshots per entity and per
//! interpolated component type, then samples a smooth value for each
//! entity at `server_tick - interpolation_delay` (default 1 tick).
//!
//! - Linear interpolation is used for scalars (`f32`) and `Vec3`.
//! - Spherical interpolation (`slerp`) is used for `Quat`.
//! - When no fresh snapshot arrives in time, the system **extrapolates**
//!   using the last-known velocity between the two buffered snapshots,
//!   capped at ~200ms (default 6 ticks at 30Hz). Past the cap the value
//!   freezes at the last buffered sample and snaps on the next arrival.
//!
//! ## Public surface
//!
//! - [`Interpolated`]: the trait a component implements to opt in to
//!   interpolation. The module ships impls for the standard scalar / vec /
//!   quat types via the helper traits ([`Interpolate`] for the math).
//! - [`SnapshotBuffer<T>`]: the two-snapshot ring keyed by `Entity`.
//! - [`InterpolationConfig`]: render delay + extrapolation cap.
//! - [`InterpolationPlugin`]: wires it into an `App`. Runs as system set
//!   `net_interp` in `Update`.
//!
//! ## Integration with replication
//!
//! `InterpolationPlugin` reads the replication fan-out when
//! `ReplicationPlugin::client` is installed, or drains
//! `Res<NetInbox<ReplicationMessage>>` directly in standalone mode. Each
//! `DeltaEntry` whose wire id matches a registered `Interpolated` type is
//! pushed into the corresponding `SnapshotBuffer<T>`: full entries decode the
//! payload, and delta entries copy the component value after replication has
//! applied it.
//!
//! Gameplay code must register every interpolated type with
//! [`InterpolationPlugin::interpolate::<T>()`] before `app.add_plugin(plugin)`.
//! When the replication client is installed, replication remains the only
//! writer of the live component and interpolation maintains
//! [`SnapshotBuffer<T>`](SnapshotBuffer) for render-time sampling. In
//! standalone interpolation mode, `net_interp_apply` writes sampled values
//! back to the component directly.
//!
//! ## Disconnect cleanup
//!
//! [`SnapshotBuffer<T>`] is keyed by `Entity` only — not by
//! `ConnectionId`. A client typically holds a single connection to the
//! server, and remote entities are addressed by their server-assigned
//! `Entity` bits. When the connection drops, the spawned entities
//! should be despawned by game code (via the despawn signal the
//! interest module emits in W4, or by manual cleanup). When the entity
//! despawns, the buffer entry becomes orphaned but harmless: a tiny
//! fixed-size `(Entity, [Snapshot; 2])` record per type. Tests cover
//! the despawn path; full GC is a W7 polish item.
//!
//! ## Schedule placement
//!
//! Per spec the system set is named `net_interp` and runs in `Update`.
//! Its work needs `&mut World` (it writes into ECS components), so it lives in
//! exclusive systems inside the `net_interp` set. The plugin declares
//! `net_sync -> net_interp` in `Update`, which makes interpolation consume the
//! replication fan-out after the client apply pass when replication is present.

pub mod buffer;
pub mod config;
pub mod interpolate;
pub mod plugin;
pub mod registry;
pub mod systems;

pub use buffer::{SnapshotBuffer, SnapshotEntry};
pub use config::{InterpolationConfig, RenderClock};
pub use interpolate::{Interpolate, Interpolated};
pub use plugin::InterpolationPlugin;
pub use registry::{InterpolatedTypeRecord, InterpolationRegistry};
pub use systems::{net_interp_apply, net_interp_ingest, NET_INTERP_SET};
