use acacia_core::engine::EntityBits;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::{Entity, Resource};

use super::MAX_ACTIVE_NETWORK_ENTITIES;
use super::error::NetworkEntityError;
use super::id::{NetworkEntityAllocator, NetworkEntityId};

static NEXT_NETWORK_ENTITY_REGISTRY_INSTANCE: AtomicU64 = AtomicU64::new(1);

fn take_network_entity_registry_instance() -> u64 {
    NEXT_NETWORK_ENTITY_REGISTRY_INSTANCE
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |next| next.checked_add(1))
        .unwrap_or(0)
}

pub struct NetworkEntityRegistry {
    instance: u64,
    revision: u64,
    pub(super) allocator: NetworkEntityAllocator,
    by_local: HashMap<Entity, NetworkEntityId>,
    by_network: HashMap<NetworkEntityId, Entity>,
}

impl NetworkEntityRegistry {
    pub fn new() -> Self {
        Self {
            instance: take_network_entity_registry_instance(),
            revision: 0,
            allocator: NetworkEntityAllocator::new(),
            by_local: HashMap::new(),
            by_network: HashMap::new(),
        }
    }

    /// Makes `entities` the replicated ones. An entity that stays keeps its
    /// id, one that leaves gives it up, and a new one gets the next id. On an
    /// error the registry is unchanged.
    pub fn reconcile(&mut self, entities: impl IntoIterator<Item = Entity>) -> Result<(), NetworkEntityError> {
        let mut desired = HashSet::new();
        for entity in entities {
            desired.insert(entity);
            if desired.len() > MAX_ACTIVE_NETWORK_ENTITIES {
                return Err(NetworkEntityError::ActiveEntityLimit);
            }
        }

        let joined = desired
            .iter()
            .copied()
            .filter(|entity| !self.by_local.contains_key(entity))
            .collect();
        let left = self
            .entities()
            .filter(|entity| !desired.contains(entity))
            .collect::<Vec<_>>();
        self.update(joined, &left)
    }

    /// Gives the entities of `joined`, which have no id, the next ones and
    /// takes those of `left` away. On an error the registry is unchanged.
    pub(crate) fn update(&mut self, mut joined: Vec<Entity>, left: &[Entity]) -> Result<(), NetworkEntityError> {
        if joined.is_empty() && left.is_empty() {
            return Ok(());
        }
        if self.by_local.len() + joined.len() > MAX_ACTIVE_NETWORK_ENTITIES + left.len() {
            return Err(NetworkEntityError::ActiveEntityLimit);
        }
        if !self.allocator.can_allocate(joined.len()) {
            return Err(NetworkEntityError::IdentitySpaceExhausted);
        }
        for entity in left {
            if let Some(id) = self.by_local.remove(entity) {
                self.by_network.remove(&id);
            }
        }
        joined.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
        for entity in joined {
            let id = self.allocator.allocate().expect("identity capacity was preflighted");
            self.by_local.insert(entity, id);
            self.by_network.insert(id, entity);
        }
        self.revision += 1;
        Ok(())
    }

    /// The replicated entities, in no order.
    pub(crate) fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.by_local.keys().copied()
    }

    /// The registry and the last change of its entities. Whoever keeps ids
    /// beside the registry compares it to learn that another writer came between.
    pub(crate) const fn state(&self) -> (u64, u64) {
        (self.instance, self.revision)
    }

    pub fn id_for(&self, entity: Entity) -> Option<NetworkEntityId> {
        self.by_local.get(&entity).copied()
    }

    pub const fn instance(&self) -> u64 {
        self.instance
    }

    pub fn local_entity(&self, id: NetworkEntityId) -> Option<Entity> {
        self.by_network.get(&id).copied()
    }

    pub fn len(&self) -> usize {
        self.by_local.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_local.is_empty()
    }
}

impl Default for NetworkEntityRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for NetworkEntityRegistry {}
