extern crate self as acacia_ecs;

#[cfg(test)]
mod test_alloc {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    pub struct ThreadCountingAllocator;

    thread_local! {
        static TRACKING: Cell<bool> = const { Cell::new(false) };
        static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
    }

    fn record_allocation() {
        let _ = TRACKING.try_with(|tracking| {
            if tracking.get() {
                let _ = ALLOCATIONS.try_with(|allocations| {
                    allocations.set(allocations.get() + 1);
                });
            }
        });
    }

    unsafe impl GlobalAlloc for ThreadCountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            record_allocation();
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            unsafe { System.dealloc(ptr, layout) };
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            record_allocation();
            unsafe { System.alloc_zeroed(layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            record_allocation();
            unsafe { System.realloc(ptr, layout, new_size) }
        }
    }

    #[global_allocator]
    static TEST_ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

    pub fn allocations_during<T>(run: impl FnOnce() -> T) -> (T, usize) {
        struct TrackingGuard;

        impl Drop for TrackingGuard {
            fn drop(&mut self) {
                TRACKING.with(|tracking| tracking.set(false));
            }
        }

        TRACKING.with(|tracking| {
            assert!(!tracking.replace(true), "allocation tracking cannot nest");
        });
        ALLOCATIONS.with(|allocations| allocations.set(0));
        let guard = TrackingGuard;
        let result = run();
        let count = ALLOCATIONS.with(Cell::get);
        drop(guard);
        (result, count)
    }
}

#[cfg(test)]
mod formal_safety_tests;

pub mod archetype;
mod borrow;
#[forbid(unsafe_code)]
pub mod change_detection;
pub mod column;
pub mod command;
#[forbid(unsafe_code)]
pub mod component;
#[forbid(unsafe_code)]
pub mod disable;
#[forbid(unsafe_code)]
pub mod dynamic;
#[forbid(unsafe_code)]
pub mod event;
// Sealed outside test builds only: the hierarchy tests call the by-id
// requirement API, whose caller contract the compiler cannot check.
#[cfg_attr(not(test), forbid(unsafe_code))]
pub mod hierarchy;
pub mod multi_instance;
mod owned_value;
pub mod query;
#[forbid(unsafe_code)]
pub mod resource;
#[forbid(unsafe_code)]
pub mod schedule;
#[forbid(unsafe_code)]
pub mod system;
#[forbid(unsafe_code)]
pub mod tags;
#[forbid(unsafe_code)]
#[cfg(feature = "dimension-2d")]
pub mod transform2d;
#[forbid(unsafe_code)]
#[cfg(feature = "dimension-3d")]
pub mod transform3d;
#[forbid(unsafe_code)]
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod transform_depth;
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
pub use command::{Bundle, Command, CommandQueue, Commands};
pub use component::Component;
pub use disable::{Active, Disabled, DisabledByParent};
pub use dynamic::DynamicComponents;
pub use event::{Event, EventQueue, Events};
pub use hierarchy::{Children, Parent};
pub use multi_instance::MultiInstanceMap;
pub use query::{
    Access, Added, Changed, LogicalAccessKey, QueryIter, QueryIterMut, QueryState,
    ReadOnlyWorldQuery, With, Without, WorldQuery,
};
pub use resource::{Resource, Resources};
#[cfg(any(feature = "profiler", test))]
pub use schedule::{enable_profiling, take_frame_timings, FrameTimingData, SystemTimingEntry};
pub use schedule::{
    ExecutionPlacement, FixedTimestep, IntoSystemConfig, Phase, PhaseExecutor, Schedule,
    ScheduleNodeKey, SystemConfig, SystemSet, DEFAULT_FIXED_DELTA_SECS,
};
pub use system::param::{EventReader, EventWriter, Query, Res, ResMut};
pub use system::{FunctionSystem, IntoSystem, System, SystemParam};
pub use tags::{GameTag, Layers, Name};
#[cfg(feature = "dimension-2d")]
pub use transform2d::{Affine2D, GlobalTransform2D, LocalTransform2D};
#[cfg(feature = "dimension-3d")]
pub use transform3d::{GlobalTransform3D, LocalTransform3D};
pub use world::World;
pub use world_access::WorldAccess;
