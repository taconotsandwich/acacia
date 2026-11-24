//! The crate's one integration test binary.

mod ease_tests;
#[cfg(all(feature = "ffi", feature = "dimension-3d"))]
mod ffi;
#[path = "../support/outcomes.rs"]
mod outcomes;
mod pool_tests;
#[cfg(all(feature = "dimension-3d", feature = "profiler"))]
mod profiler_tests;
#[cfg(feature = "dimension-3d")]
mod property_tests;
#[cfg(feature = "dimension-3d")]
mod snapshot_tests;
#[cfg(feature = "dimension-3d")]
mod system_tests;

#[cfg(feature = "audio")]
mod audio_targets;

mod awaiting;

#[cfg(feature = "dimension-3d")]
mod boundary_equivalence;

#[cfg(all(feature = "camera-2d", feature = "camera-3d"))]
mod camera_targets;

mod capacity;

#[cfg(feature = "dimension-3d")]
mod capacity_lifecycle;

#[cfg(feature = "dimension-3d")]
mod channels;

mod colors;

mod composition_storage;

mod curves;

mod diagnostics;

#[cfg(feature = "dimension-3d")]
mod direct_starts;

mod dispatch;

#[cfg(feature = "dimension-3d")]
mod effects;

#[cfg(feature = "dimension-3d")]
mod forced_completion;

#[cfg(feature = "dimension-3d")]
mod group_incremental;

#[cfg(feature = "dimension-3d")]
mod helpers;

mod identity;

mod integration_contracts;

#[cfg(feature = "dimension-3d")]
mod manual_maintenance;

mod notification_order;

mod observer_ownership;

#[cfg(feature = "dimension-3d")]
mod one_shot;

#[cfg(feature = "dimension-3d")]
mod ownership;

#[cfg(feature = "dimension-3d")]
mod preview;

mod repeat;

mod reset;

#[cfg(feature = "dimension-3d")]
mod schedule;

#[cfg(feature = "dimension-3d")]
mod scheduled_diagnostics;

#[cfg(feature = "dimension-3d")]
mod seek;

#[cfg(feature = "dimension-3d")]
mod sequence;

#[cfg(feature = "dimension-3d")]
mod sequence_easing;

mod serialization;

#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
mod targets;

#[cfg(feature = "dimension-3d")]
mod timeline;

mod typed_bindings;

mod unobserved;

#[cfg(feature = "dimension-3d")]
mod write_failures;
