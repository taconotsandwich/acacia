use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;

use super::{BehaviorInstance, BehaviorInstanceGuard, BehaviorInstanceHandle, BehaviorOwner};
use crate::TaskExit;
use crate::engine::TaskWorld;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BehaviorInstanceId(u64);

impl BehaviorInstanceId {
    pub const INVALID: Self = Self(0);

    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    pub const fn value(self) -> u64 {
        self.0
    }

    fn new(index: usize, generation: u32) -> Self {
        Self((u64::from(generation) << 32) | (index as u64 + 1))
    }

    fn parts(self) -> Option<(usize, u32)> {
        let encoded_index = self.0 as u32;
        if encoded_index == 0 {
            return None;
        }
        Some(((encoded_index - 1) as usize, (self.0 >> 32) as u32))
    }
}

/// What native owner cleanup ended. `exits` lists the tasks that were still active.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReleasedOwner {
    pub instances: usize,
    pub exits: Vec<TaskExit>,
}

/// The behaviour instances running on an entity. A clone leaves them off the
/// copy, which starts its own.
#[derive(Debug, Default, acacia_ecs::Component)]
#[component(clone = skip)]
pub struct BehaviorRuntimeSet {
    slots: Vec<Slot>,
    free: Vec<usize>,
    len: usize,
}

#[derive(Debug)]
struct Slot {
    generation: u32,
    value: Option<BehaviorInstanceHandle>,
}

impl BehaviorRuntimeSet {
    /// Holds `handle` in the set of `entity`, a new one where it has none.
    /// `None` when `entity` is gone or `world` runs no behavior.
    pub fn insert_on(world: &mut World, entity: Entity, handle: BehaviorInstanceHandle) -> Option<BehaviorInstanceId> {
        if let Some(mut set) = world.get_component_mut::<Self>(entity) {
            return Some(set.insert_handle(handle));
        }
        world
            .component_registry()
            .get(ComponentTypeId::of::<Self>())
            .filter(|_| world.is_alive(entity))?;
        let mut set = Self::default();
        let id = set.insert_handle(handle);
        world.add_component(entity, set);
        Some(id)
    }

    /// Lets go of `handle` in the set of `entity`, and of a set it leaves empty.
    #[cfg(feature = "native-scripts")]
    pub(crate) fn remove_on(world: &mut World, entity: Entity, handle: &BehaviorInstanceHandle) {
        let emptied = world
            .get_component_mut::<Self>(entity)
            .is_some_and(|mut set| set.remove_handle(handle) && set.is_empty());
        if emptied {
            world.remove_component::<Self>(entity);
        }
    }

    pub fn insert(&mut self, instance: BehaviorInstance) -> BehaviorInstanceId {
        self.insert_handle(BehaviorInstanceHandle::new(instance))
    }

    /// Holds an instance that a brain drives through its own handle.
    pub fn insert_handle(&mut self, handle: BehaviorInstanceHandle) -> BehaviorInstanceId {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index];
            debug_assert!(slot.value.is_none());
            slot.value = Some(handle);
            self.len += 1;
            return BehaviorInstanceId::new(index, slot.generation);
        }

        let index = self.slots.len();
        self.slots.push(Slot {
            generation: 1,
            value: Some(handle),
        });
        self.len += 1;
        BehaviorInstanceId::new(index, 1)
    }

    /// Every instance, locked while the caller keeps its guard.
    pub fn iter(&self) -> impl Iterator<Item = (BehaviorInstanceId, BehaviorInstanceGuard<'_>)> {
        self.handles().map(|(id, handle)| (id, handle.lock()))
    }

    /// The instance `id` names, locked until the guard drops.
    pub fn get(&self, id: BehaviorInstanceId) -> Option<BehaviorInstanceGuard<'_>> {
        let (index, generation) = id.parts()?;
        let slot = self.slots.get(index)?;
        let handle = slot.value.as_ref().filter(|_| slot.generation == generation)?;
        Some(handle.lock())
    }

    pub fn remove(&mut self, id: BehaviorInstanceId) -> Option<BehaviorInstanceHandle> {
        let (index, generation) = id.parts()?;
        let slot = self.slots.get_mut(index)?;
        if slot.generation != generation {
            return None;
        }
        let removed = slot.value.take()?;
        slot.generation = slot.generation.wrapping_add(1).max(1);
        self.free.push(index);
        self.len -= 1;
        Some(removed)
    }

    /// Lets go of the instance `handle` shares, if the set holds it.
    #[cfg(feature = "native-scripts")]
    fn remove_handle(&mut self, handle: &BehaviorInstanceHandle) -> bool {
        let id = self.handles().find_map(|(id, held)| held.is(handle).then_some(id));
        id.is_some_and(|id| self.remove(id).is_some())
    }

    /// Removes every instance `owner` holds, ending each execution and its
    /// native tasks without running script code.
    pub fn remove_owner(&mut self, owner: BehaviorOwner, world: &TaskWorld<'_>) -> ReleasedOwner {
        let ids = self
            .handles()
            .filter_map(|(id, handle)| (handle.lock().owner() == owner).then_some(id))
            .collect::<Vec<_>>();
        let mut released = ReleasedOwner::default();
        for id in ids {
            if let Some(handle) = self.remove(id) {
                released.instances += 1;
                released.exits.extend(handle.lock().release(world));
            }
        }
        released
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn handles(&self) -> impl Iterator<Item = (BehaviorInstanceId, &BehaviorInstanceHandle)> {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            let handle = slot.value.as_ref()?;
            Some((BehaviorInstanceId::new(index, slot.generation), handle))
        })
    }
}
