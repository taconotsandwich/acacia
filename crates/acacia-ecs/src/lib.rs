#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

pub mod engine;
pub mod script;

#[cfg(all(test, not(feature = "std")))]
#[macro_use]
extern crate std;

extern crate self as acacia_ecs;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(test)]
#[path = "tests/formal_safety_tests/mod.rs"]
#[cfg(feature = "parallel")]
mod formal_safety_tests;

pub mod archetype;
mod borrow;
pub mod change_detection;
pub mod column;
pub mod command;
pub mod component;
pub mod disable;
pub mod dynamic;
pub mod event;
pub mod hierarchy;
pub mod id_map;
pub mod multi_instance;
pub mod node_guard;
mod owned_value;
pub mod query;
pub mod resource;
pub mod schedule;
pub mod system;
pub mod tags;
#[cfg(feature = "dimension-2d")]
pub mod transform2d;
#[cfg(feature = "dimension-3d")]
pub mod transform3d;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod transform_depth;
mod transform_motion;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod transform_propagation;
pub mod world;
pub mod world_access;

pub use acacia_core::Entity;
// Re-exported so the script crates can name the real component-identity type
// through `acacia_ecs` (their only ECS dependency) rather than widening deps
// onto `acacia_core`/`acacia_reflect` directly. Mirrors the `Entity` re-export.
pub use acacia_core::ComponentTypeId;
// Re-exported alongside `ComponentTypeId` so the script crates can name the host
// component registry through `acacia_ecs` (their only ECS dependency) - the
// declared-access parallel runner projects it out of a `WorldAccess` to
// resolve component names to ids without forming `&World`.
pub use acacia_core::ComponentRegistry;
pub use acacia_derive::Component;
pub use archetype::{ArchetypeTable, Archetypes};
pub use borrow::{Borrow, BorrowMut};
pub use change_detection::{ChangeCursor, ChangeRead, ChangeReader, ComponentChange};
pub use column::{ComponentSlot, ComponentSlotMut, SplitBorrow};
pub use command::{Bundle, Command, CommandQueue, Commands};
pub use component::{Component, ComponentClone, EnableableComponent, MapEntities};
pub use disable::{ActivityChange, ComponentActivityChange, Disabled};
pub use dynamic::DynamicComponents;
pub use event::{Event, EventQueue, Events};
pub use hierarchy::{Children, Parent};
pub use multi_instance::MultiInstanceMap;
pub use query::{
    Access, Active, Activity, ActivityPolicy, Added, Changed, Deactivated, IncludeInactive, LogicalAccessKey, MutRef,
    QueryIter, QueryIterMut, QueryOne, QueryPolicy, QueryState, ReadOnlyWorldQuery, With, Without, WorldQuery,
};
pub use resource::{Resource, Resources};
pub use schedule::{
    DEFAULT_FIXED_DELTA_SECS, ExecutionPlacement, FixedTimestep, FrameExecution, IntoSystemConfig, Phase,
    PhaseExecutor, Schedule, ScheduleNodeKey, SystemConfig, SystemSet,
};
#[cfg(any(feature = "profiler", all(test, feature = "std")))]
pub use schedule::{
    FrameTimingData, ProfilingDetailLevel, SystemTimingEntry, enable_profiling, set_profiling_detail,
    take_frame_timings,
};
pub use system::param::{ActiveQuery, AllQuery, EventReader, EventWriter, Query, Res, ResMut};
pub use system::{
    Condition, FunctionSystem, IntoCondition, IntoSystem, System, SystemParam, component_changed, resource_changed,
    resource_exists,
};
pub mod layers;
pub use layers::{CollisionFilter, PhysicsLayerMask, RenderLayers};
pub use tags::{Name, TagError, TagId, TagMatch, TagQuery, TagQueryMode, TagRegistry, Tags};
pub use transform_motion::{TransformMotionResets, TransformTeleportError};
#[cfg(feature = "dimension-2d")]
pub use transform2d::{Transform2D, WorldTransform2D, decompose_affine_2d};
#[cfg(feature = "dimension-3d")]
pub use transform3d::{Transform3D, WorldTransform3D};
pub use world::{ComponentRef, ComponentView, ComponentViewMut, DynamicComponentError, InstanceLookupError, World};
pub use world_access::{ComponentRow, ComponentRowMut, WorldAccess};
