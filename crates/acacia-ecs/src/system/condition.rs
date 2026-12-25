//! Questions about the world that decide whether a system runs.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::change_detection::{ChangeCursor, ChangeRead};
use crate::component::Component;
use crate::query::access::Access;
use crate::query::filter::{Added, Changed, QueryFilter};
use crate::query::policy::{Active, IncludeInactive};
use crate::query::state::QueryState;
use crate::resource::Resource;
use crate::world::World;
use crate::world_access::WorldAccess;

use super::function_system::{FunctionSystem, System, SystemFunction};
use super::param::{Res, SystemParam};

/// A question about the world that a system waits on. It only reads.
pub trait Condition: Send + Sync + 'static {
    fn access(&self) -> &Access;

    fn initialize(&mut self, world: &mut World);

    /// Whether the system is to run now. A change the condition tells of is
    /// told until [`system_ran`](Self::system_ran).
    fn holds(&mut self, world: WorldAccess<'_>) -> bool;

    /// The system ran, and every change up to `cursor` is behind it.
    fn system_ran(&mut self, cursor: ChangeCursor);
}

/// Convert something into a [`Condition`]: a function of system parameters
/// that gives back a `bool`, or one of the conditions supplied here.
pub trait IntoCondition<Params>: Sized {
    type Condition: Condition;
    fn into_condition(self) -> Self::Condition;

    /// Hold when this condition holds or `other` does. A change either of
    /// them tells of is told until the system ran.
    fn or<OtherParams>(self, other: impl IntoCondition<OtherParams>) -> impl IntoCondition<()> {
        Either {
            first: self.into_condition(),
            second: other.into_condition(),
            access: Access::new(),
        }
    }
}

impl<F, Params> IntoCondition<Params> for F
where
    F: SystemFunction<Params, bool>,
    Params: SystemParam + 'static,
{
    type Condition = FunctionSystem<F, Params, bool>;

    fn into_condition(self) -> Self::Condition {
        FunctionSystem::new(self)
    }
}

impl<F, Params> Condition for FunctionSystem<F, Params, bool>
where
    F: SystemFunction<Params, bool>,
    Params: SystemParam + 'static,
{
    fn access(&self) -> &Access {
        self.declared_access()
    }

    fn initialize(&mut self, world: &mut World) {
        self.prepare(world);
    }

    fn holds(&mut self, world: WorldAccess<'_>) -> bool {
        self.call(world)
    }

    fn system_ran(&mut self, cursor: ChangeCursor) {
        self.advance(cursor);
    }
}

struct Either<First, Second> {
    first: First,
    second: Second,
    access: Access,
}

impl<First: Condition, Second: Condition> IntoCondition<()> for Either<First, Second> {
    type Condition = Self;

    fn into_condition(self) -> Self {
        self
    }
}

impl<First: Condition, Second: Condition> Condition for Either<First, Second> {
    fn access(&self) -> &Access {
        &self.access
    }

    fn initialize(&mut self, world: &mut World) {
        self.first.initialize(world);
        self.second.initialize(world);
        self.access.merge(self.first.access());
        self.access.merge(self.second.access());
    }

    fn holds(&mut self, world: WorldAccess<'_>) -> bool {
        self.first.holds(world) || self.second.holds(world)
    }

    fn system_ran(&mut self, cursor: ChangeCursor) {
        self.first.system_ran(cursor);
        self.second.system_ran(cursor);
    }
}

/// Holds while `R` is in the world.
pub fn resource_exists<R: Resource>() -> impl IntoCondition<(Option<Res<'static, R>>,)> {
    |resource: Option<Res<'_, R>>| resource.is_some()
}

/// Holds when `R` was inserted or written since the system last ran, and
/// before its first run whenever `R` is in the world. A removal is not told.
pub fn resource_changed<R: Resource>() -> impl IntoCondition<(Option<Res<'static, R>>,)> {
    |resource: Option<Res<'_, R>>| resource.is_some_and(|resource| resource.is_changed())
}

/// Holds when a `T` was added, written or made active since the system last
/// ran, on any entity, active or not. Before the system's first run it holds
/// whenever there is a `T`.
///
/// It reads one summary per table that has a `T`, so it can also hold for a
/// row that has gone since. A removed, despawned or deactivated `T` is not
/// told by itself.
pub fn component_changed<T: Component>() -> impl IntoCondition<()> {
    ComponentChanged::<T> {
        tables: None,
        last_run: ChangeCursor::START,
        access: Access::new(),
    }
}

struct ComponentChanged<T: Component> {
    tables: Option<QueryState<&'static T, IncludeInactive, Changed<T>>>,
    last_run: ChangeCursor,
    access: Access,
}

impl<T: Component> IntoCondition<()> for ComponentChanged<T> {
    type Condition = Self;

    fn into_condition(self) -> Self {
        self
    }
}

impl<T: Component> Condition for ComponentChanged<T> {
    fn access(&self) -> &Access {
        &self.access
    }

    fn initialize(&mut self, world: &mut World) {
        <Changed<T> as QueryFilter<Active>>::update_access(&mut self.access);
        self.tables = Some(QueryState::new(world));
    }

    fn holds(&mut self, world: WorldAccess<'_>) -> bool {
        let tables = self.tables.as_mut().expect("condition not initialized");
        let archetypes = world.archetypes();
        tables.update_archetypes(archetypes);
        let read = ChangeRead::new(self.last_run, world.change_cursor());
        tables.matched_archetypes().iter().any(|&id| {
            let table = archetypes.get(id);
            if table.is_empty() {
                return false;
            }
            // For a whole table, `Active` tells of the writes to inactive
            // rows too, and besides of the rows made active.
            let rows = <Changed<T> as QueryFilter<Active>>::init_fetch(table);
            <Changed<T> as QueryFilter<Active>>::matches_any_row(&rows, read)
                || <Added<T> as QueryFilter<Active>>::matches_any_row(&rows, read)
        })
    }

    fn system_ran(&mut self, cursor: ChangeCursor) {
        self.last_run = cursor;
    }
}

/// A system that runs only while all of its conditions hold.
///
/// A frame that skips it leaves the change cursors of its parameters where
/// they were, so its next run sees every change since its last one. The
/// conditions move on with the system and not when they are asked: a change
/// one of them tells of waits while another holds the system back, and what
/// the system itself writes does not make it run again. Its commands are
/// applied after it, so what they write does.
pub(crate) struct ConditionalSystem {
    conditions: Vec<Box<dyn Condition>>,
    system: Box<dyn System>,
    access: Access,
}

impl ConditionalSystem {
    pub(crate) fn new(conditions: Vec<Box<dyn Condition>>, system: Box<dyn System>) -> Self {
        Self {
            conditions,
            system,
            access: Access::new(),
        }
    }
}

impl System for ConditionalSystem {
    fn name(&self) -> &str {
        self.system.name()
    }

    fn access(&self) -> &Access {
        &self.access
    }

    fn run_shared(&mut self, world: WorldAccess<'_>) {
        if !self.conditions.iter_mut().all(|condition| condition.holds(world)) {
            return;
        }
        self.system.run_shared(world);
        let cursor = world.change_cursor();
        for condition in &mut self.conditions {
            condition.system_ran(cursor);
        }
    }

    fn initialize(&mut self, world: &mut World) {
        for condition in &mut self.conditions {
            condition.initialize(world);
            assert!(
                condition.access().only_reads(),
                "a run condition of system `{}` writes to the world",
                self.system.name(),
            );
            self.access.merge(condition.access());
        }
        self.system.initialize(world);
        self.access.merge(self.system.access());
    }

    fn flush_commands(&mut self, world: &mut World) -> bool {
        self.system.flush_commands(world)
    }
}

#[cfg(test)]
#[path = "../tests/system/condition/mod.rs"]
mod tests;
