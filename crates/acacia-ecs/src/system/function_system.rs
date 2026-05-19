use crate::change_detection::ConsumerId;
use crate::query::access::Access;
use crate::world::World;
use crate::world_cell::UnsafeWorldCell;

use super::param::SystemParam;

/// A runnable system. Each system is a function that can be run against a World.
pub trait System: Send + Sync {
    fn name(&self) -> &str;
    fn access(&self) -> &Access;

    /// Run the system using an UnsafeWorldCell (for the scheduler).
    ///
    /// # Safety
    ///
    /// The caller must guarantee that no other system is concurrently
    /// accessing the same data.
    unsafe fn run_unsafe(&mut self, world: UnsafeWorldCell<'_>);

    /// Run the system with exclusive world access.
    fn run(&mut self, world: &mut World) {
        // SAFETY: we hold &mut World, so exclusive access is guaranteed.
        unsafe {
            let cell = UnsafeWorldCell::new(world);
            self.run_unsafe(cell);
        }
    }

    fn initialize(&mut self, world: &mut World);

    /// Flush any pending command queues owned by this system's parameters.
    /// Returns true if any commands were applied. Default: no-op.
    fn flush_commands(&mut self, _world: &mut World) -> bool {
        false
    }

    /// Return all consumer ids registered by this system's query params.
    /// Used by the executor to clear per-consumer change bits after execution.
    fn consumer_ids(&self) -> Vec<ConsumerId> {
        Vec::new()
    }
}

/// Convert something into a `System`.
pub trait IntoSystem<Params> {
    type System: System;
    fn into_system(self) -> Self::System;
}

/// A system backed by a plain Rust function.
pub struct FunctionSystem<F, Params: SystemParam> {
    func: F,
    name: String,
    state: Option<Params::State>,
    access: Access,
}

macro_rules! impl_into_system {
    () => {
        impl<F> IntoSystem<()> for F
        where
            F: Fn() + Send + Sync + 'static,
        {
            type System = FunctionSystem<F, ()>;

            fn into_system(self) -> Self::System {
                FunctionSystem {
                    name: std::any::type_name::<F>().to_string(),
                    func: self,
                    state: None,
                    access: Access::new(),
                }
            }
        }

        impl<F> System for FunctionSystem<F, ()>
        where
            F: Fn() + Send + Sync + 'static,
        {
            fn name(&self) -> &str {
                &self.name
            }

            fn access(&self) -> &Access {
                &self.access
            }

            unsafe fn run_unsafe(&mut self, _world: UnsafeWorldCell<'_>) {
                (self.func)();
            }

            fn initialize(&mut self, _world: &mut World) {
                self.state = Some(());
            }

            fn flush_commands(&mut self, _world: &mut World) -> bool {
                false
            }
        }
    };
    ($($name:ident),+) => {
        #[allow(non_snake_case)]
        impl<Func, $($name: SystemParam + 'static),+> IntoSystem<($($name,)+)> for Func
        where
            Func: Fn($($name),+) + Send + Sync + 'static,
            for<'w> Func: Fn($($name::Item<'w>),+),
        {
            type System = FunctionSystem<Func, ($($name,)+)>;

            fn into_system(self) -> Self::System {
                FunctionSystem {
                    name: std::any::type_name::<Func>().to_string(),
                    func: self,
                    state: None,
                    access: Access::new(),
                }
            }
        }

        #[allow(non_snake_case)]
        impl<Func, $($name: SystemParam + 'static),+> System for FunctionSystem<Func, ($($name,)+)>
        where
            Func: Fn($($name),+) + Send + Sync + 'static,
            for<'w> Func: Fn($($name::Item<'w>),+),
        {
            fn name(&self) -> &str {
                &self.name
            }

            fn access(&self) -> &Access {
                &self.access
            }

            unsafe fn run_unsafe(&mut self, world: UnsafeWorldCell<'_>) {
                let state = self.state.as_mut().expect("system not initialized");
                let ($($name,)+) = state;
                let params = ($($name::get_param($name, world),)+);
                let ($($name,)+) = params;
                (self.func)($($name),+);
            }

            fn initialize(&mut self, world: &mut World) {
                let state = <($($name,)+) as SystemParam>::init_state(world);
                <($($name,)+) as SystemParam>::update_access(&state, &mut self.access);
                self.state = Some(state);
            }

            fn consumer_ids(&self) -> Vec<ConsumerId> {
                if let Some(state) = &self.state {
                    <($($name,)+) as SystemParam>::consumer_ids(state)
                } else {
                    Vec::new()
                }
            }

            fn flush_commands(&mut self, world: &mut World) -> bool {
                if let Some(state) = &mut self.state {
                    <($($name,)+) as SystemParam>::flush(state, world)
                } else {
                    false
                }
            }
        }
    };
}

impl_into_system!();
impl_into_system!(P0);
impl_into_system!(P0, P1);
impl_into_system!(P0, P1, P2);
impl_into_system!(P0, P1, P2, P3);
impl_into_system!(P0, P1, P2, P3, P4);
impl_into_system!(P0, P1, P2, P3, P4, P5);
impl_into_system!(P0, P1, P2, P3, P4, P5, P6);
impl_into_system!(P0, P1, P2, P3, P4, P5, P6, P7);
impl_into_system!(P0, P1, P2, P3, P4, P5, P6, P7, P8);
impl_into_system!(P0, P1, P2, P3, P4, P5, P6, P7, P8, P9);
impl_into_system!(P0, P1, P2, P3, P4, P5, P6, P7, P8, P9, P10);
impl_into_system!(P0, P1, P2, P3, P4, P5, P6, P7, P8, P9, P10, P11);

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use acacia_core::Entity;

    use crate::component::{Health, Position, Velocity};
    use crate::query::filter::{Added, Changed};
    use crate::resource::Resource;
    use crate::system::param::{Query, Res, ResMut};

    use super::*;

    struct GameTime {
        dt: f32,
    }
    impl Resource for GameTime {}

    struct Score {
        points: u32,
    }
    impl Resource for Score {}

    #[test]
    fn zero_param_system() {
        fn my_system() {}
        let mut sys = my_system.into_system();
        let mut world = World::new();
        sys.initialize(&mut world);
        sys.run(&mut world);
    }

    #[test]
    fn query_system_iterates() {
        fn count_positions(query: Query<&Position>) {
            let mut count = 0;
            for _pos in query.iter() {
                count += 1;
            }
            assert_eq!(count, 2);
        }
        let mut world = World::new();
        let e1 = world.spawn();
        world.insert(
            e1,
            Position {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        );
        let e2 = world.spawn();
        world.insert(
            e2,
            Position {
                x: 2.0,
                y: 0.0,
                z: 0.0,
            },
        );

        let mut sys = count_positions.into_system();
        sys.initialize(&mut world);
        sys.run(&mut world);
    }

    #[test]
    fn res_system_reads_resource() {
        fn read_time(time: Res<GameTime>) {
            assert_eq!(time.dt, 0.016);
        }
        let mut world = World::new();
        world.insert_resource(GameTime { dt: 0.016 });

        let mut sys = read_time.into_system();
        sys.initialize(&mut world);
        sys.run(&mut world);
    }

    #[test]
    fn res_mut_system_modifies_resource() {
        fn increment_score(mut score: ResMut<Score>) {
            score.points += 10;
        }
        let mut world = World::new();
        world.insert_resource(Score { points: 0 });

        let mut sys = increment_score.into_system();
        sys.initialize(&mut world);
        sys.run(&mut world);

        assert_eq!(world.resource::<Score>().points, 10);
    }

    #[test]
    fn multi_param_system() {
        fn complex_system(mut query: Query<&mut Health>, time: Res<GameTime>) {
            for health in query.iter_mut() {
                assert!(time.dt > 0.0);
                assert_eq!(health.hp, 100);
            }
        }
        let mut world = World::new();
        world.insert_resource(GameTime { dt: 0.016 });
        let e = world.spawn();
        world.insert(e, Health { hp: 100 });

        let mut sys = complex_system.into_system();
        sys.initialize(&mut world);
        sys.run(&mut world);
    }

    #[test]
    fn access_conflict_between_systems() {
        fn writer(_query: Query<&mut Position>) {}
        fn reader(_query: Query<&Position>) {}

        let mut sys_a = writer.into_system();
        let mut sys_b = reader.into_system();

        let mut world = World::new();
        sys_a.initialize(&mut world);
        sys_b.initialize(&mut world);

        assert!(sys_a.access().conflicts_with(sys_b.access()));
    }

    #[test]
    fn no_conflict_different_components() {
        fn sys_a(_q: Query<&mut Position>) {}
        fn sys_b(_q: Query<&mut Velocity>) {}

        let mut a = sys_a.into_system();
        let mut b = sys_b.into_system();

        let mut world = World::new();
        a.initialize(&mut world);
        b.initialize(&mut world);

        assert!(!a.access().conflicts_with(b.access()));
    }

    #[test]
    fn changed_filter_declares_component_read_access() {
        fn reader(_query: Query<Entity, Changed<Health>>) {}
        fn writer(_query: Query<&mut Health>) {}

        let mut read_sys = reader.into_system();
        let mut write_sys = writer.into_system();
        let mut world = World::new();
        read_sys.initialize(&mut world);
        write_sys.initialize(&mut world);

        assert!(
            read_sys.access().conflicts_with(write_sys.access()),
            "Changed<Health> must conflict with Health writers that update dirty bits"
        );
    }

    #[test]
    fn added_filter_declares_component_read_access() {
        fn reader(_query: Query<Entity, Added<Health>>) {}
        fn writer(_query: Query<&mut Health>) {}

        let mut read_sys = reader.into_system();
        let mut write_sys = writer.into_system();
        let mut world = World::new();
        read_sys.initialize(&mut world);
        write_sys.initialize(&mut world);

        assert!(
            read_sys.access().conflicts_with(write_sys.access()),
            "Added<Health> must conflict with Health writers touching change-bit storage"
        );
    }

    #[test]
    fn mutable_query_can_use_added_filter_on_same_component() {
        fn mutate_added(mut query: Query<&mut Health, Added<Health>>) {
            for health in query.iter_mut() {
                health.hp += 1;
            }
        }

        let mut world = World::new();
        let mut sys = mutate_added.into_system();
        sys.initialize(&mut world);

        let e = world.spawn();
        world.insert(e, Health { hp: 10 });

        sys.run(&mut world);

        assert_eq!(world.get::<Health>(e), Some(&Health { hp: 11 }));
    }

    #[test]
    fn system_has_name() {
        fn my_named_system() {}
        let sys = my_named_system.into_system();
        assert!(sys.name().contains("my_named_system"));
    }

    #[test]
    #[should_panic(expected = "conflict")]
    fn intra_system_param_conflict_detected() {
        fn bad(_a: ResMut<Score>, _b: ResMut<Score>) {}
        let mut world = World::new();
        world.insert_resource(Score { points: 0 });
        let mut sys = bad.into_system();
        sys.initialize(&mut world);
    }
}
