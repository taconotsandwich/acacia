//! Rust-backed tweening for component property interpolation. See spec 7f.

pub mod completion;
pub mod ease;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod pool;
pub mod property;
pub mod registry;
pub mod system;

// Re-exports (only types that exist so far; expanded as batches complete)
pub use completion::{CompletionQueueFfi, CompletionTable, TweenCompleted, TweenCompletedFfiEntry};
pub use pool::{LoopMode, TweenData, TweenId, TweenPool, TweenState, TweenValue};
pub use property::TweenProperty;
pub use registry::TweenRegistry;
pub use system::{tween_system_exclusive, tween_system_tick};

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

pub struct TweenPlugin {
    pub capacity: u32,
}

impl Default for TweenPlugin {
    fn default() -> Self {
        Self { capacity: 4096 }
    }
}

impl Plugin for TweenPlugin {
    fn build(&self, app: &mut App) {
        app.world.register_event::<completion::TweenCompleted>();
        if app.world.get_resource::<pool::TweenPool>().is_none() {
            app.add_resource(pool::TweenPool::new(self.capacity));
        }
        if app
            .world
            .get_resource::<registry::TweenRegistry>()
            .is_none()
        {
            app.add_resource(registry::TweenRegistry::default());
        }
        if app
            .world
            .get_resource::<completion::CompletionTable>()
            .is_none()
        {
            app.add_resource(completion::CompletionTable::new(self.capacity / 4));
        }
        if app
            .world
            .get_resource::<completion::CompletionQueueFfi>()
            .is_none()
        {
            app.add_resource(completion::CompletionQueueFfi::default());
        }
        app.add_exclusive_system(Phase::Update, system::tween_system_exclusive);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_default_capacity() {
        assert_eq!(TweenPlugin::default().capacity, 4096);
    }

    #[test]
    fn build_inserts_all_resources_when_absent() {
        let mut app = App::new();
        TweenPlugin { capacity: 64 }.build(&mut app);

        assert!(app.world.get_resource::<pool::TweenPool>().is_some());
        assert!(app
            .world
            .get_resource::<registry::TweenRegistry>()
            .is_some());
        assert!(app
            .world
            .get_resource::<completion::CompletionTable>()
            .is_some());
        assert!(app
            .world
            .get_resource::<completion::CompletionQueueFfi>()
            .is_some());
    }

    #[test]
    fn build_preserves_existing_resources() {
        // Pre-populate every resource so build() takes the `is_none() == false`
        // branches and leaves the existing instances untouched.
        let mut app = App::new();
        app.add_resource(pool::TweenPool::new(8));
        app.add_resource(registry::TweenRegistry::default());
        app.add_resource(completion::CompletionTable::new(2));
        app.add_resource(completion::CompletionQueueFfi::default());

        TweenPlugin { capacity: 64 }.build(&mut app);

        // The pre-sized pool/table survive (capacity 8 / 2, not 64 / 16).
        assert_eq!(
            app.world
                .get_resource::<completion::CompletionTable>()
                .unwrap()
                .capacity(),
            2
        );
    }
}
