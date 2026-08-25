use alloc::string::{String, ToString};

use crate::query::access::Access;
use crate::world::World;
use crate::world_access::WorldAccess;

use super::param::SystemParam;

/// A runnable system. Each system is a function that can be run against a World.
pub trait System: Send + Sync {
    fn name(&self) -> &str;
    fn access(&self) -> &Access;

    /// Run the system against a shared world, as the scheduler does.
    fn run_shared(&mut self, world: WorldAccess<'_>);

    /// Run the system with exclusive world access.
    fn run(&mut self, world: &mut World) {
        let cell = WorldAccess::from_world(world);
        self.run_shared(cell);
    }

    fn initialize(&mut self, world: &mut World);

    /// Flush any pending command queues owned by this system's parameters.
    /// Returns true if any commands were applied. Default: no-op.
    fn flush_commands(&mut self, _world: &mut World) -> bool {
        false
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
                    name: core::any::type_name::<F>().to_string(),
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

            fn run_shared(&mut self, _world: WorldAccess<'_>) {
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
                    name: core::any::type_name::<Func>().to_string(),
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

            fn run_shared(&mut self, world: WorldAccess<'_>) {
                let state = self.state.as_mut().expect("system not initialized");
                {
                    let ($($name,)+) = &mut *state;
                    let params = ($($name::get_param($name, world),)+);
                    let ($($name,)+) = params;
                    (self.func)($($name),+);
                }
                let cursor = world.change_cursor();
                <($($name,)+) as SystemParam>::advance_change_cursors(state, cursor);
            }

            fn initialize(&mut self, world: &mut World) {
                let state = <($($name,)+) as SystemParam>::init_state(world);
                <($($name,)+) as SystemParam>::update_access(&state, &mut self.access);
                self.state = Some(state);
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
#[path = "../tests/system/function_system/mod.rs"]
mod tests;
