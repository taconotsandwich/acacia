use super::{BehaviorInstance, BehaviorOwner};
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
    value: Option<BehaviorInstance>,
}

impl BehaviorRuntimeSet {
    pub fn insert(&mut self, instance: BehaviorInstance) -> BehaviorInstanceId {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index];
            debug_assert!(slot.value.is_none());
            slot.value = Some(instance);
            self.len += 1;
            return BehaviorInstanceId::new(index, slot.generation);
        }

        let index = self.slots.len();
        self.slots.push(Slot {
            generation: 1,
            value: Some(instance),
        });
        self.len += 1;
        BehaviorInstanceId::new(index, 1)
    }

    pub fn iter(&self) -> impl Iterator<Item = (BehaviorInstanceId, &BehaviorInstance)> {
        self.slots.iter().enumerate().filter_map(|(index, slot)| {
            let instance = slot.value.as_ref()?;
            Some((BehaviorInstanceId::new(index, slot.generation), instance))
        })
    }

    pub fn get(&self, id: BehaviorInstanceId) -> Option<&BehaviorInstance> {
        let (index, generation) = id.parts()?;
        let slot = self.slots.get(index)?;
        (slot.generation == generation).then_some(slot.value.as_ref()).flatten()
    }

    pub fn get_mut(&mut self, id: BehaviorInstanceId) -> Option<&mut BehaviorInstance> {
        let (index, generation) = id.parts()?;
        let slot = self.slots.get_mut(index)?;
        (slot.generation == generation).then_some(slot.value.as_mut()).flatten()
    }

    pub fn remove(&mut self, id: BehaviorInstanceId) -> Option<BehaviorInstance> {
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

    /// Removes every instance `owner` holds, ending each execution and its
    /// native tasks without running managed code.
    pub fn remove_owner(&mut self, owner: BehaviorOwner, world: &TaskWorld<'_>) -> ReleasedOwner {
        let ids = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                slot.value
                    .as_ref()
                    .filter(|instance| instance.owner() == owner)
                    .map(|_| BehaviorInstanceId::new(index, slot.generation))
            })
            .collect::<Vec<_>>();
        let mut released = ReleasedOwner::default();
        for id in ids {
            if let Some(mut instance) = self.remove(id) {
                released.instances += 1;
                released.exits.extend(instance.release(world));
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
}
