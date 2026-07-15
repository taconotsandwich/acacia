extern crate self as acacia_ecs;

pub mod archetype;
pub mod blob_vec;
pub mod change_detection;
pub mod command;
pub mod component;
pub mod disable;
pub mod dynamic;
pub mod event;
pub mod hierarchy;
pub mod multi_instance;
pub mod query;
pub mod resource;
pub mod schedule;
pub mod system;
pub mod tags;
pub mod transform2d;
pub mod transform3d;
mod transform_depth;
pub mod world;
pub mod world_cell;

pub use acacia_derive::Component;
pub use archetype::{ArchetypeTable, Archetypes};
pub use blob_vec::BlobVec;
pub use change_detection::{ChangeCursor, ChangeRead, ChangeReader, ComponentChange};
pub use command::{Bundle, Command, CommandQueue, Commands};
pub use component::Component;
pub use disable::{Active, Disabled, DisabledByParent};
pub use dynamic::DynamicComponents;
pub use event::{Event, EventQueue, Events};
pub use hierarchy::{Children, Parent};
pub use multi_instance::MultiInstanceMap;
pub use query::{
    Access, Added, Changed, LogicalAccessKey, QueryIter, QueryState, ReadOnlyWorldQuery, With,
    Without, WorldQuery,
};
pub use resource::{Resource, Resources};
pub use schedule::{
    enable_profiling, take_frame_timings, ExecutionPlacement, FixedTimestep, FrameTimingData,
    IntoSystemConfig, Phase, PhaseExecutor, Schedule, ScheduleNodeKey, SystemConfig, SystemSet,
    SystemTimingEntry,
};
pub use system::param::{EventReader, EventWriter, Query, Res, ResMut};
pub use system::{FunctionSystem, IntoSystem, System, SystemParam};
pub use tags::{GameTag, Layers, Name};
pub use transform2d::{Affine2D, GlobalTransform2D, LocalTransform2D};
pub use transform3d::{GlobalTransform3D, LocalTransform3D};
pub use world::World;
pub use world_cell::UnsafeWorldCell;
