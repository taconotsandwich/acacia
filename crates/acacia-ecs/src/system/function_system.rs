use alloc::string::{String, ToString};
use core::marker::PhantomData;

use crate::change_detection::ChangeCursor;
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

/// A function that takes its parameters from the world and gives back `Out`.
pub trait SystemFunction<Params: SystemParam, Out>: Send + Sync + 'static {
    fn call(&self, params: Params::Item<'_>) -> Out;
}

/// A plain Rust function with the state of its parameters. One that gives
/// back nothing is a system.
pub struct FunctionSystem<F, Params: SystemParam, Out = ()> {
    func: F,
    name: String,
    state: Option<Params::State>,
    access: Access,
    _out: PhantomData<fn() -> Out>,
}

impl<F, Params, Out> FunctionSystem<F, Params, Out>
where
    F: SystemFunction<Params, Out>,
    Params: SystemParam,
{
    pub(crate) fn new(func: F) -> Self {
        Self {
            name: core::any::type_name::<F>().to_string(),
            func,
            state: None,
            access: Access::new(),
            _out: PhantomData,
        }
    }

    pub(crate) fn declared_access(&self) -> &Access {
        &self.access
    }

    pub(crate) fn prepare(&mut self, world: &mut World) {
        let state = Params::init_state(world);
        Params::update_access(&state, &mut self.access);
        self.state = Some(state);
    }

    /// Call the function. Its parameters go on telling of the same changes
    /// until [`advance`](Self::advance).
    pub(crate) fn call(&mut self, world: WorldAccess<'_>) -> Out {
        let state = self.state.as_mut().expect("system not initialized");
        self.func.call(Params::get_param(state, world))
    }

    /// Count every change up to `cursor` as seen.
    pub(crate) fn advance(&mut self, cursor: ChangeCursor) {
        let state = self.state.as_mut().expect("system not initialized");
        Params::advance_change_cursors(state, cursor);
    }
}

impl<F, Params> IntoSystem<Params> for F
where
    F: SystemFunction<Params, ()>,
    Params: SystemParam + 'static,
{
    type System = FunctionSystem<F, Params>;

    fn into_system(self) -> Self::System {
        FunctionSystem::new(self)
    }
}

impl<F, Params> System for FunctionSystem<F, Params>
where
    F: SystemFunction<Params, ()>,
    Params: SystemParam,
{
    fn name(&self) -> &str {
        &self.name
    }

    fn access(&self) -> &Access {
        self.declared_access()
    }

    fn run_shared(&mut self, world: WorldAccess<'_>) {
        self.call(world);
        self.advance(world.change_cursor());
    }

    fn initialize(&mut self, world: &mut World) {
        self.prepare(world);
    }

    fn flush_commands(&mut self, world: &mut World) -> bool {
        self.state.as_mut().is_some_and(|state| Params::flush(state, world))
    }
}

macro_rules! impl_system_function {
    ($($name:ident),*) => {
        #[allow(non_snake_case)]
        impl<Func, Out, $($name: SystemParam),*> SystemFunction<($($name,)*), Out> for Func
        where
            Func: Fn($($name),*) -> Out + Send + Sync + 'static,
            for<'w> Func: Fn($($name::Item<'w>),*) -> Out,
        {
            fn call(&self, params: <($($name,)*) as SystemParam>::Item<'_>) -> Out {
                let ($($name,)*) = params;
                self($($name),*)
            }
        }
    };
}

impl_system_function!();
impl_system_function!(P0);
impl_system_function!(P0, P1);
impl_system_function!(P0, P1, P2);
impl_system_function!(P0, P1, P2, P3);
impl_system_function!(P0, P1, P2, P3, P4);
impl_system_function!(P0, P1, P2, P3, P4, P5);
impl_system_function!(P0, P1, P2, P3, P4, P5, P6);
impl_system_function!(P0, P1, P2, P3, P4, P5, P6, P7);
impl_system_function!(P0, P1, P2, P3, P4, P5, P6, P7, P8);
impl_system_function!(P0, P1, P2, P3, P4, P5, P6, P7, P8, P9);
impl_system_function!(P0, P1, P2, P3, P4, P5, P6, P7, P8, P9, P10);
impl_system_function!(P0, P1, P2, P3, P4, P5, P6, P7, P8, P9, P10, P11);

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/system/function_system/mod.rs"]
mod tests;
