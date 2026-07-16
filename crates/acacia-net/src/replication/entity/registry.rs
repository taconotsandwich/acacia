use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::{Entity, Resource};

use super::error::NetworkEntityError;
use super::id::{NetworkEntityAllocator, NetworkEntityId};
use super::MAX_ACTIVE_NETWORK_ENTITIES;

static NEXT_NETWORK_ENTITY_REGISTRY_INSTANCE: AtomicU64 = AtomicU64::new(1);

fn take_network_entity_registry_instance() -> u64 {
    NEXT_NETWORK_ENTITY_REGISTRY_INSTANCE
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
            next.checked_add(1)
        })
        .unwrap_or(0)
}

pub struct NetworkEntityRegistry {
    instance: u64,
    pub(super) allocator: NetworkEntityAllocator,
    by_local: HashMap<Entity, NetworkEntityId>,
    by_network: HashMap<NetworkEntityId, Entity>,
    domains_by_local: HashMap<Entity, u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NetworkEntityRegistryDomain {
    Components,
    EcsIr,
}

impl NetworkEntityRegistryDomain {
    const fn bit(self) -> u8 {
        match self {
            Self::Components => 1,
            Self::EcsIr => 2,
        }
    }
}

impl NetworkEntityRegistry {
    pub fn new() -> Self {
        Self {
            instance: take_network_entity_registry_instance(),
            allocator: NetworkEntityAllocator::new(),
            by_local: HashMap::new(),
            by_network: HashMap::new(),
            domains_by_local: HashMap::new(),
        }
    }

    pub fn reconcile_domain(
        &mut self,
        domain: NetworkEntityRegistryDomain,
        entities: impl IntoIterator<Item = Entity>,
    ) -> Result<(), NetworkEntityError> {
        let mut desired = HashSet::new();
        for entity in entities {
            desired.insert(entity);
            if desired.len() > MAX_ACTIVE_NETWORK_ENTITIES {
                return Err(NetworkEntityError::ActiveEntityLimit);
            }
        }

        let domain_bit = domain.bit();
        let removed = self
            .domains_by_local
            .iter()
            .filter_map(|(entity, domains)| {
                (domains & domain_bit != 0 && !desired.contains(entity)).then_some(*entity)
            })
            .collect::<Vec<_>>();
        let mut added = desired
            .into_iter()
            .filter(|entity| {
                self.domains_by_local
                    .get(entity)
                    .is_none_or(|domains| domains & domain_bit == 0)
            })
            .collect::<Vec<_>>();
        added.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));

        let physical_removals = removed
            .iter()
            .filter(|entity| self.domains_by_local.get(entity) == Some(&domain_bit))
            .count();
        let physical_additions = added
            .iter()
            .filter(|entity| !self.by_local.contains_key(entity))
            .count();
        let projected = self
            .by_local
            .len()
            .checked_sub(physical_removals)
            .and_then(|len| len.checked_add(physical_additions))
            .ok_or(NetworkEntityError::ActiveEntityLimit)?;
        if projected > MAX_ACTIVE_NETWORK_ENTITIES {
            return Err(NetworkEntityError::ActiveEntityLimit);
        }
        if !self.allocator.can_allocate(physical_additions) {
            return Err(NetworkEntityError::IdentitySpaceExhausted);
        }

        for entity in removed {
            let domains = self
                .domains_by_local
                .get_mut(&entity)
                .expect("domain member has registry state");
            *domains &= !domain_bit;
            if *domains != 0 {
                continue;
            }
            self.domains_by_local.remove(&entity);
            let id = self
                .by_local
                .remove(&entity)
                .expect("domain member has a network identity");
            self.by_network.remove(&id);
        }

        for entity in added {
            if let Some(domains) = self.domains_by_local.get_mut(&entity) {
                *domains |= domain_bit;
                continue;
            }
            let id = self
                .allocator
                .allocate()
                .expect("identity capacity was preflighted");
            self.by_local.insert(entity, id);
            self.by_network.insert(id, entity);
            self.domains_by_local.insert(entity, domain_bit);
        }
        Ok(())
    }

    pub fn domain_contains(&self, domain: NetworkEntityRegistryDomain, entity: Entity) -> bool {
        self.domains_by_local
            .get(&entity)
            .is_some_and(|domains| domains & domain.bit() != 0)
    }

    pub fn domain_entities(&self, domain: NetworkEntityRegistryDomain) -> Vec<Entity> {
        let mut entities = self
            .domains_by_local
            .iter()
            .filter_map(|(entity, domains)| (domains & domain.bit() != 0).then_some(*entity))
            .collect::<Vec<_>>();
        entities.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
        entities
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

    pub fn next_raw(&self) -> Option<u64> {
        self.allocator.next_raw()
    }

    pub fn pairs(&self) -> Vec<(NetworkEntityId, Entity)> {
        let mut pairs: Vec<(NetworkEntityId, Entity)> = self
            .by_network
            .iter()
            .map(|(network_id, entity)| (*network_id, *entity))
            .collect::<Vec<_>>();
        pairs.sort_unstable_by_key(|(network_id, _)| network_id.get());
        pairs
    }
}

impl Default for NetworkEntityRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for NetworkEntityRegistry {}
