extern crate self as acacia_ecs;

pub mod archetype;
pub mod blob_vec;
pub mod change_detection;
pub mod command;
pub mod component;
pub mod disable;
pub mod dynamic;
pub mod dynamic_script_fields;
pub mod event;
pub mod hierarchy;
pub mod multi_instance;
pub mod pending_script_fields;
pub mod query;
pub mod resource;
pub mod schedule;
pub mod script_host;
pub mod script_slot;
pub mod script_type_map;
pub mod system;
pub mod tags;
pub mod transform2d;
pub mod transform3d;
pub mod world;
pub mod world_cell;

pub use acacia_derive::Component;
pub use archetype::{ArchetypeTable, Archetypes};
pub use blob_vec::BlobVec;
pub use change_detection::{AtomicBitVec, ChangeDetection, ConsumerId};
pub use command::{Bundle, Command, CommandQueue, Commands};
pub use component::Component;
pub use disable::{Active, Disabled, DisabledByParent};
pub use dynamic::DynamicComponents;
pub use dynamic_script_fields::{DynamicFieldEncoding, DynamicFieldValue, DynamicScriptFields};
pub use event::{Event, EventQueue, Events};
pub use hierarchy::{Children, Parent};
pub use multi_instance::MultiInstanceMap;
pub use pending_script_fields::PendingScriptFields;
pub use query::{
    Access, Added, Changed, QueryIter, QueryState, ReadOnlyWorldQuery, With, Without, WorldQuery,
};
pub use resource::{Resource, Resources};
pub use schedule::{
    enable_profiling, take_frame_timings, FixedTimestep, FrameTimingData, IntoSystemConfig, Phase,
    PhaseExecutor, Schedule, SystemConfig, SystemSet, SystemTimingEntry,
};
pub use script_host::{CallbackMask, GCHandle, ScriptHost, ScriptTypeId};
pub use script_slot::ScriptSlot;
pub use script_type_map::ScriptTypeMap;
pub use system::param::{EventReader, EventWriter, Query, Res, ResMut};
pub use system::{FunctionSystem, IntoSystem, System, SystemParam};
pub use tags::{GameTag, Layers, Name};
pub use transform2d::{Affine2D, GlobalTransform2D, LocalTransform2D};
pub use transform3d::{GlobalTransform3D, LocalTransform3D};
pub use world::World;
pub use world_cell::UnsafeWorldCell;
