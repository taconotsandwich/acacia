use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::{Entity, Resource};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::core::net::ConnectionId;

pub const MAX_ACTIVE_NETWORK_ENTITIES: usize = 65_536;
pub const MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER: usize = 65_536;
pub const MAX_NETWORK_ENTITY_MAPPINGS: usize = 262_144;
pub const MAX_NETWORK_ENTITY_PEERS: usize = 1_024;

static NEXT_NETWORK_ENTITY_REGISTRY_INSTANCE: AtomicU64 = AtomicU64::new(1);

fn take_network_entity_registry_instance() -> u64 {
    NEXT_NETWORK_ENTITY_REGISTRY_INSTANCE
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
            next.checked_add(1)
        })
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct NetworkEntityId(NonZeroU64);

impl NetworkEntityId {
    pub const fn new(raw: u64) -> Option<Self> {
        match NonZeroU64::new(raw) {
            Some(raw) => Some(Self(raw)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

impl TryFrom<u64> for NetworkEntityId {
    type Error = NetworkEntityError;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(NetworkEntityError::MalformedIdentity(value))
    }
}

impl From<NetworkEntityId> for u64 {
    fn from(value: NetworkEntityId) -> Self {
        value.get()
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum NetworkEntityError {
    #[error("network entity id {0} is invalid")]
    MalformedIdentity(u64),
    #[error("network entity id space is exhausted")]
    IdentitySpaceExhausted,
    #[error("network entity registry instance space is exhausted")]
    RegistryInstanceSpaceExhausted,
    #[error("network entity registry changed from instance {previous} to {current} while authoritative mappings were active")]
    RegistryInstanceChanged { previous: u64, current: u64 },
    #[error("active network entity limit reached ({MAX_ACTIVE_NETWORK_ENTITIES})")]
    ActiveEntityLimit,
    #[error("network entity peer limit reached ({MAX_NETWORK_ENTITY_PEERS})")]
    PeerLimit,
    #[error(
        "per-peer network entity mapping limit reached ({MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER})"
    )]
    PeerMappingLimit,
    #[error("global network entity mapping limit reached ({MAX_NETWORK_ENTITY_MAPPINGS})")]
    GlobalMappingLimit,
    #[error("peer {peer:?} already maps network entity {network_id:?}")]
    DuplicateNetworkIdentity {
        peer: ConnectionId,
        network_id: NetworkEntityId,
    },
    #[error("peer {peer:?} already maps local entity {entity:?}")]
    DuplicateLocalEntity { peer: ConnectionId, entity: Entity },
    #[error(
        "peer {peer:?} already owns inbound domain {domain:?} for network entity {network_id:?}"
    )]
    DuplicateInboundDomain {
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    },
    #[error(
        "peer {peer:?} does not own inbound domain {domain:?} for network entity {network_id:?}"
    )]
    MissingInboundDomain {
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    },
    #[error("peer {peer:?} network entity {network_id:?} is not an inbound mapping")]
    ExpectedInboundMapping {
        peer: ConnectionId,
        network_id: NetworkEntityId,
    },
    #[error("peer {peer:?} network entity {network_id:?} is not a shared-local mapping")]
    ExpectedSharedLocalMapping {
        peer: ConnectionId,
        network_id: NetworkEntityId,
    },
}

#[derive(Debug)]
pub struct NetworkEntityAllocator {
    next: u64,
}

impl NetworkEntityAllocator {
    pub const fn new() -> Self {
        Self { next: 1 }
    }

    pub fn allocate(&mut self) -> Result<NetworkEntityId, NetworkEntityError> {
        let id =
            NetworkEntityId::new(self.next).ok_or(NetworkEntityError::IdentitySpaceExhausted)?;
        self.next = self.next.checked_add(1).unwrap_or(0);
        Ok(id)
    }

    pub const fn next_raw(&self) -> Option<u64> {
        if self.next == 0 {
            None
        } else {
            Some(self.next)
        }
    }

    fn can_allocate(&self, count: usize) -> bool {
        if count == 0 {
            return true;
        }
        self.next != 0 && count as u64 <= u64::MAX - self.next + 1
    }
}

impl Default for NetworkEntityAllocator {
    fn default() -> Self {
        Self::new()
    }
}

pub struct NetworkEntityRegistry {
    instance: u64,
    allocator: NetworkEntityAllocator,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InboundEntityDomain {
    Components,
    EcsIr,
}

impl InboundEntityDomain {
    const fn bit(self) -> u8 {
        match self {
            Self::Components => 1,
            Self::EcsIr => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundEntityLeaseState {
    Active,
    Reserved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InboundEntityRelease {
    pub network_id: NetworkEntityId,
    pub entity: Entity,
    pub previous_state: InboundEntityLeaseState,
    pub physical_removed: bool,
}

#[derive(Debug, Clone, Copy)]
enum MappingOwnership {
    Inbound { active: u8, reserved: u8 },
    SharedLocal,
}

impl MappingOwnership {
    fn inbound_state(self, domain: InboundEntityDomain) -> Option<InboundEntityLeaseState> {
        match self {
            Self::Inbound {
                active,
                reserved: _,
            } if active & domain.bit() != 0 => Some(InboundEntityLeaseState::Active),
            Self::Inbound { reserved, .. } if reserved & domain.bit() != 0 => {
                Some(InboundEntityLeaseState::Reserved)
            }
            _ => None,
        }
    }

    fn inbound_lease_count(self) -> usize {
        match self {
            Self::Inbound { active, reserved } => (active | reserved).count_ones() as usize,
            Self::SharedLocal => 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct EntityMapping {
    entity: Entity,
    ownership: MappingOwnership,
}

#[derive(Default)]
struct PeerMappings {
    by_network: HashMap<NetworkEntityId, EntityMapping>,
    by_local: HashMap<Entity, NetworkEntityId>,
}

pub struct NetworkEntityMappings {
    by_peer: HashMap<ConnectionId, PeerMappings>,
    owners_by_local: HashMap<Entity, HashMap<ConnectionId, NetworkEntityId>>,
    total: usize,
    shared_local_registry_instance: Option<u64>,
}

impl NetworkEntityMappings {
    pub fn new() -> Self {
        Self {
            by_peer: HashMap::new(),
            owners_by_local: HashMap::new(),
            total: 0,
            shared_local_registry_instance: None,
        }
    }

    pub fn bind_shared_local_registry(
        &mut self,
        registry_instance: u64,
    ) -> Result<(), NetworkEntityError> {
        if registry_instance == 0 {
            return Err(NetworkEntityError::RegistryInstanceSpaceExhausted);
        }
        let Some(previous) = self.shared_local_registry_instance else {
            self.shared_local_registry_instance = Some(registry_instance);
            return Ok(());
        };
        if previous == registry_instance {
            return Ok(());
        }
        let has_shared_local = self.by_peer.values().any(|mappings| {
            mappings
                .by_network
                .values()
                .any(|mapping| matches!(mapping.ownership, MappingOwnership::SharedLocal))
        });
        if has_shared_local {
            return Err(NetworkEntityError::RegistryInstanceChanged {
                previous,
                current: registry_instance,
            });
        }
        self.shared_local_registry_instance = Some(registry_instance);
        Ok(())
    }

    pub fn insert(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
        domain: InboundEntityDomain,
    ) -> Result<(), NetworkEntityError> {
        self.insert_inbound(peer, network_id, entity, domain, false)
    }

    pub fn reserve(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
        domain: InboundEntityDomain,
    ) -> Result<(), NetworkEntityError> {
        self.insert_inbound(peer, network_id, entity, domain, true)
    }

    pub fn insert_shared_local(
        &mut self,
        registry_instance: u64,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
    ) -> Result<(), NetworkEntityError> {
        self.bind_shared_local_registry(registry_instance)?;
        self.check_new_mapping(peer, network_id, entity, true)?;
        let mappings = self.by_peer.entry(peer).or_default();
        mappings.by_network.insert(
            network_id,
            EntityMapping {
                entity,
                ownership: MappingOwnership::SharedLocal,
            },
        );
        mappings.by_local.insert(entity, network_id);
        let previous = self
            .owners_by_local
            .entry(entity)
            .or_default()
            .insert(peer, network_id);
        debug_assert!(previous.is_none());
        self.total += 1;
        Ok(())
    }

    fn insert_inbound(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
        domain: InboundEntityDomain,
        reserved: bool,
    ) -> Result<(), NetworkEntityError> {
        if let Some(mapping) = self
            .by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_network.get(&network_id))
            .copied()
        {
            if !matches!(mapping.ownership, MappingOwnership::Inbound { .. }) {
                return Err(NetworkEntityError::ExpectedInboundMapping { peer, network_id });
            }
            if mapping.entity != entity {
                return Err(NetworkEntityError::DuplicateNetworkIdentity { peer, network_id });
            }
            if mapping.ownership.inbound_state(domain).is_some() {
                return Err(NetworkEntityError::DuplicateInboundDomain {
                    peer,
                    network_id,
                    domain,
                });
            }
            let mapping = self
                .by_peer
                .get_mut(&peer)
                .and_then(|mappings| mappings.by_network.get_mut(&network_id))
                .expect("inbound mapping was validated");
            let MappingOwnership::Inbound {
                active,
                reserved: reserved_domains,
            } = &mut mapping.ownership
            else {
                unreachable!("inbound mapping was validated")
            };
            if reserved {
                *reserved_domains |= domain.bit();
            } else {
                *active |= domain.bit();
            }
            return Ok(());
        }

        self.check_new_mapping(peer, network_id, entity, false)?;
        let mappings = self.by_peer.entry(peer).or_default();
        mappings.by_network.insert(
            network_id,
            EntityMapping {
                entity,
                ownership: MappingOwnership::Inbound {
                    active: if reserved { 0 } else { domain.bit() },
                    reserved: if reserved { domain.bit() } else { 0 },
                },
            },
        );
        mappings.by_local.insert(entity, network_id);
        let previous = self
            .owners_by_local
            .entry(entity)
            .or_default()
            .insert(peer, network_id);
        debug_assert!(previous.is_none());
        self.total += 1;
        Ok(())
    }

    fn check_new_mapping(
        &self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
        allow_shared_local: bool,
    ) -> Result<(), NetworkEntityError> {
        if let Some(mappings) = self.by_peer.get(&peer) {
            if mappings.by_network.contains_key(&network_id) {
                return Err(NetworkEntityError::DuplicateNetworkIdentity { peer, network_id });
            }
            if mappings.by_local.contains_key(&entity) {
                return Err(NetworkEntityError::DuplicateLocalEntity { peer, entity });
            }
            if mappings.by_network.len() >= MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER {
                return Err(NetworkEntityError::PeerMappingLimit);
            }
        } else if self.by_peer.len() >= MAX_NETWORK_ENTITY_PEERS {
            return Err(NetworkEntityError::PeerLimit);
        }
        if self.total >= MAX_NETWORK_ENTITY_MAPPINGS {
            return Err(NetworkEntityError::GlobalMappingLimit);
        }
        if let Some(owners) = self.owners_by_local.get(&entity) {
            let conflict = owners.iter().find_map(|(owner, owner_network_id)| {
                let ownership = self
                    .by_peer
                    .get(owner)
                    .and_then(|mappings| mappings.by_network.get(owner_network_id))
                    .map(|mapping| mapping.ownership)?;
                (!allow_shared_local || !matches!(ownership, MappingOwnership::SharedLocal))
                    .then_some(*owner)
            });
            if let Some(owner) = conflict {
                return Err(NetworkEntityError::DuplicateLocalEntity {
                    peer: owner,
                    entity,
                });
            }
        }
        Ok(())
    }

    pub fn resolve_inbound(
        &self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
    ) -> Result<Option<Entity>, NetworkEntityError> {
        let Some(mapping) = self
            .by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_network.get(&network_id))
        else {
            return Ok(None);
        };
        if matches!(mapping.ownership, MappingOwnership::Inbound { .. }) {
            Ok(Some(mapping.entity))
        } else {
            Err(NetworkEntityError::ExpectedInboundMapping { peer, network_id })
        }
    }

    pub fn inbound_state(
        &self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Result<Option<InboundEntityLeaseState>, NetworkEntityError> {
        let Some(mapping) = self
            .by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_network.get(&network_id))
        else {
            return Ok(None);
        };
        match mapping.ownership {
            MappingOwnership::Inbound { .. } => Ok(mapping.ownership.inbound_state(domain)),
            MappingOwnership::SharedLocal => {
                Err(NetworkEntityError::ExpectedInboundMapping { peer, network_id })
            }
        }
    }

    pub fn hydrate_reserved(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Result<Option<Entity>, NetworkEntityError> {
        let Some(mapping) = self
            .by_peer
            .get_mut(&peer)
            .and_then(|mappings| mappings.by_network.get_mut(&network_id))
        else {
            return Ok(None);
        };
        let MappingOwnership::Inbound { active, reserved } = &mut mapping.ownership else {
            return Err(NetworkEntityError::ExpectedInboundMapping { peer, network_id });
        };
        let bit = domain.bit();
        if *reserved & bit == 0 {
            return Ok(None);
        }
        *reserved &= !bit;
        *active |= bit;
        Ok(Some(mapping.entity))
    }

    pub fn restore_reservation(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Result<bool, NetworkEntityError> {
        let Some(mapping) = self
            .by_peer
            .get_mut(&peer)
            .and_then(|mappings| mappings.by_network.get_mut(&network_id))
        else {
            return Ok(false);
        };
        let MappingOwnership::Inbound { active, reserved } = &mut mapping.ownership else {
            return Err(NetworkEntityError::ExpectedInboundMapping { peer, network_id });
        };
        let bit = domain.bit();
        if *active & bit == 0 {
            return Ok(false);
        }
        *active &= !bit;
        *reserved |= bit;
        Ok(true)
    }

    pub fn check_capacity(
        &self,
        peer: ConnectionId,
        additional: usize,
    ) -> Result<(), NetworkEntityError> {
        if additional == 0 {
            return Ok(());
        }
        let peer_len = self.peer_len(peer);
        if peer_len == 0
            && !self.by_peer.contains_key(&peer)
            && self.by_peer.len() >= MAX_NETWORK_ENTITY_PEERS
        {
            return Err(NetworkEntityError::PeerLimit);
        }
        if peer_len.saturating_add(additional) > MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER {
            return Err(NetworkEntityError::PeerMappingLimit);
        }
        if self.total.saturating_add(additional) > MAX_NETWORK_ENTITY_MAPPINGS {
            return Err(NetworkEntityError::GlobalMappingLimit);
        }
        Ok(())
    }

    pub fn resolve(&self, peer: ConnectionId, network_id: NetworkEntityId) -> Option<Entity> {
        self.by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_network.get(&network_id))
            .map(|mapping| mapping.entity)
    }

    pub fn network_id(&self, peer: ConnectionId, entity: Entity) -> Option<NetworkEntityId> {
        self.by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_local.get(&entity).copied())
    }

    pub fn pairs(&self, peer: ConnectionId) -> Vec<(NetworkEntityId, Entity)> {
        let mut pairs: Vec<(NetworkEntityId, Entity)> = self
            .by_peer
            .get(&peer)
            .map(|mappings| {
                mappings
                    .by_network
                    .iter()
                    .map(|(id, mapping)| (*id, mapping.entity))
                    .collect()
            })
            .unwrap_or_default();
        pairs.sort_unstable_by_key(|(network_id, _)| network_id.get());
        pairs
    }

    pub fn inbound_pairs(
        &self,
        peer: ConnectionId,
        domain: InboundEntityDomain,
    ) -> Vec<(NetworkEntityId, Entity)> {
        let mut pairs = self
            .by_peer
            .get(&peer)
            .map(|mappings| {
                mappings
                    .by_network
                    .iter()
                    .filter_map(|(network_id, mapping)| {
                        mapping
                            .ownership
                            .inbound_state(domain)
                            .map(|_| (*network_id, mapping.entity))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        pairs.sort_unstable_by_key(|(network_id, _)| network_id.get());
        pairs
    }

    pub fn shared_local_pairs(&self, peer: ConnectionId) -> Vec<(NetworkEntityId, Entity)> {
        let mut pairs = self
            .by_peer
            .get(&peer)
            .map(|mappings| {
                mappings
                    .by_network
                    .iter()
                    .filter_map(|(network_id, mapping)| {
                        matches!(mapping.ownership, MappingOwnership::SharedLocal)
                            .then_some((*network_id, mapping.entity))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        pairs.sort_unstable_by_key(|(network_id, _)| network_id.get());
        pairs
    }

    pub fn peers(&self) -> Vec<ConnectionId> {
        let mut peers = self.by_peer.keys().copied().collect::<Vec<_>>();
        peers.sort_unstable_by_key(|peer| peer.0);
        peers
    }

    pub fn release_inbound(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Result<InboundEntityRelease, NetworkEntityError> {
        let (entity, previous_state, physical_removed) = {
            let mapping = self
                .by_peer
                .get_mut(&peer)
                .and_then(|mappings| mappings.by_network.get_mut(&network_id))
                .ok_or(NetworkEntityError::MissingInboundDomain {
                    peer,
                    network_id,
                    domain,
                })?;
            let missing_error = if matches!(mapping.ownership, MappingOwnership::SharedLocal) {
                NetworkEntityError::ExpectedInboundMapping { peer, network_id }
            } else {
                NetworkEntityError::MissingInboundDomain {
                    peer,
                    network_id,
                    domain,
                }
            };
            let previous_state = mapping
                .ownership
                .inbound_state(domain)
                .ok_or(missing_error)?;
            let MappingOwnership::Inbound { active, reserved } = &mut mapping.ownership else {
                unreachable!("inbound ownership was validated")
            };
            match previous_state {
                InboundEntityLeaseState::Active => *active &= !domain.bit(),
                InboundEntityLeaseState::Reserved => *reserved &= !domain.bit(),
            }
            (
                mapping.entity,
                previous_state,
                mapping.ownership.inbound_lease_count() == 0,
            )
        };
        if physical_removed {
            let removed = self.remove_physical(peer, network_id);
            debug_assert_eq!(removed, Some(entity));
        }
        Ok(InboundEntityRelease {
            network_id,
            entity,
            previous_state,
            physical_removed,
        })
    }

    pub fn inbound_release_removes_physical(
        &self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Result<bool, NetworkEntityError> {
        let mapping = self
            .by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_network.get(&network_id))
            .ok_or(NetworkEntityError::MissingInboundDomain {
                peer,
                network_id,
                domain,
            })?;
        match mapping.ownership {
            MappingOwnership::Inbound { .. }
                if mapping.ownership.inbound_state(domain).is_some() =>
            {
                Ok(mapping.ownership.inbound_lease_count() == 1)
            }
            MappingOwnership::Inbound { .. } => Err(NetworkEntityError::MissingInboundDomain {
                peer,
                network_id,
                domain,
            }),
            MappingOwnership::SharedLocal => {
                Err(NetworkEntityError::ExpectedInboundMapping { peer, network_id })
            }
        }
    }

    pub fn clear_inbound_peer(
        &mut self,
        peer: ConnectionId,
        domain: InboundEntityDomain,
    ) -> Result<Vec<InboundEntityRelease>, NetworkEntityError> {
        let mut network_ids = self
            .by_peer
            .get(&peer)
            .map(|mappings| {
                mappings
                    .by_network
                    .iter()
                    .filter_map(|(network_id, mapping)| {
                        mapping.ownership.inbound_state(domain).map(|_| *network_id)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        network_ids.sort_unstable_by_key(|network_id| network_id.get());
        network_ids
            .into_iter()
            .map(|network_id| self.release_inbound(peer, network_id, domain))
            .collect()
    }

    pub fn remove_shared_local(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
    ) -> Result<Option<Entity>, NetworkEntityError> {
        let Some(mapping) = self
            .by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_network.get(&network_id))
            .copied()
        else {
            return Ok(None);
        };
        if !matches!(mapping.ownership, MappingOwnership::SharedLocal) {
            return Err(NetworkEntityError::ExpectedSharedLocalMapping { peer, network_id });
        }
        Ok(self.remove_physical(peer, network_id))
    }

    pub fn remove_shared_local_entity(
        &mut self,
        peer: ConnectionId,
        entity: Entity,
    ) -> Result<Option<NetworkEntityId>, NetworkEntityError> {
        let Some(network_id) = self
            .by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_local.get(&entity))
            .copied()
        else {
            return Ok(None);
        };
        self.remove_shared_local(peer, network_id)?;
        Ok(Some(network_id))
    }

    pub fn clear_shared_local_peer(&mut self, peer: ConnectionId) -> Vec<Entity> {
        let mut network_ids = self
            .by_peer
            .get(&peer)
            .map(|mappings| {
                mappings
                    .by_network
                    .iter()
                    .filter_map(|(network_id, mapping)| {
                        matches!(mapping.ownership, MappingOwnership::SharedLocal)
                            .then_some(*network_id)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        network_ids.sort_unstable_by_key(|network_id| network_id.get());
        let mut entities = Vec::with_capacity(network_ids.len());
        for network_id in network_ids {
            let entity = self
                .remove_shared_local(peer, network_id)
                .expect("shared-local mapping was selected by ownership")
                .expect("selected shared-local mapping exists");
            entities.push(entity);
        }
        entities.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
        entities
    }

    pub fn peer_len(&self, peer: ConnectionId) -> usize {
        self.by_peer
            .get(&peer)
            .map(|mappings| mappings.by_network.len())
            .unwrap_or(0)
    }

    pub fn len(&self) -> usize {
        self.total
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    fn remove_reverse_owner(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
    ) {
        let empty = {
            let owners = self
                .owners_by_local
                .get_mut(&entity)
                .expect("mapped entity has reverse-owner state");
            debug_assert_eq!(owners.remove(&peer), Some(network_id));
            owners.is_empty()
        };
        if empty {
            self.owners_by_local.remove(&entity);
        }
    }

    fn remove_physical(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
    ) -> Option<Entity> {
        let (entity, empty) = {
            let mappings = self.by_peer.get_mut(&peer)?;
            let mapping = mappings.by_network.remove(&network_id)?;
            mappings.by_local.remove(&mapping.entity);
            (mapping.entity, mappings.by_network.is_empty())
        };
        self.remove_reverse_owner(peer, network_id, entity);
        self.total -= 1;
        if empty {
            self.by_peer.remove(&peer);
        }
        Some(entity)
    }
}

impl Default for NetworkEntityMappings {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for NetworkEntityMappings {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocator_is_monotonic_and_never_returns_zero() {
        let mut allocator = NetworkEntityAllocator::new();
        assert_eq!(allocator.allocate().unwrap().get(), 1);
        assert_eq!(allocator.allocate().unwrap().get(), 2);
        assert_eq!(allocator.next_raw(), Some(3));

        allocator.next = u64::MAX;
        assert!(allocator.can_allocate(1));
        assert_eq!(allocator.allocate().unwrap().get(), u64::MAX);
        assert!(!allocator.can_allocate(1));
        assert_eq!(
            allocator.allocate(),
            Err(NetworkEntityError::IdentitySpaceExhausted)
        );
    }

    #[test]
    fn registry_allocates_new_entities_in_stable_local_order() {
        let mut registry = NetworkEntityRegistry::new();
        let high = Entity::new(10, 1);
        let low = Entity::new(2, 1);
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [high, low])
            .unwrap();
        assert_eq!(registry.id_for(low).unwrap().get(), 1);
        assert_eq!(registry.id_for(high).unwrap().get(), 2);

        registry
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [high])
            .unwrap();
        let replacement = Entity::new(2, 2);
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [high, replacement])
            .unwrap();
        assert_eq!(registry.id_for(replacement).unwrap().get(), 3);
        assert_eq!(
            registry.pairs(),
            vec![
                (NetworkEntityId::new(2).unwrap(), high),
                (NetworkEntityId::new(3).unwrap(), replacement),
            ]
        );
    }

    #[test]
    fn registry_replacement_has_a_distinct_instance_even_when_ids_repeat() {
        let entity = Entity::new(1, 1);
        let mut first = NetworkEntityRegistry::new();
        let mut replacement = NetworkEntityRegistry::new();
        first
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [entity])
            .unwrap();
        replacement
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [entity])
            .unwrap();

        assert_eq!(first.id_for(entity), replacement.id_for(entity));
        assert_ne!(first.instance(), replacement.instance());
    }

    #[test]
    fn shared_local_registry_replacement_is_rejected_until_mappings_are_cleared() {
        let peer = ConnectionId(9);
        let entity = Entity::new(1, 1);
        let id = NetworkEntityId::new(1).unwrap();
        let first = NetworkEntityRegistry::new();
        let replacement = NetworkEntityRegistry::new();
        let mut mappings = NetworkEntityMappings::new();
        mappings
            .bind_shared_local_registry(first.instance())
            .unwrap();
        mappings
            .insert_shared_local(first.instance(), peer, id, entity)
            .unwrap();

        assert_eq!(
            mappings.bind_shared_local_registry(replacement.instance()),
            Err(NetworkEntityError::RegistryInstanceChanged {
                previous: first.instance(),
                current: replacement.instance(),
            })
        );
        assert_eq!(mappings.clear_shared_local_peer(peer), vec![entity]);
        mappings
            .bind_shared_local_registry(replacement.instance())
            .unwrap();
    }

    #[test]
    fn registry_reconcile_is_atomic_when_identity_space_is_exhausted() {
        let mut registry = NetworkEntityRegistry::new();
        let original = Entity::new(1, 1);
        let replacement = Entity::new(2, 1);
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [original])
            .unwrap();
        let original_id = registry.id_for(original);
        registry.allocator.next = 0;

        assert_eq!(
            registry.reconcile_domain(NetworkEntityRegistryDomain::Components, [replacement]),
            Err(NetworkEntityError::IdentitySpaceExhausted)
        );
        assert_eq!(registry.id_for(original), original_id);
        assert_eq!(registry.id_for(replacement), None);
    }

    #[test]
    fn registry_domain_reconciliation_keeps_union_identities_stable_and_monotonic() {
        let component_only = Entity::new(1, 1);
        let shared = Entity::new(2, 1);
        let script_only = Entity::new(3, 1);
        let mut registry = NetworkEntityRegistry::new();
        registry
            .reconcile_domain(
                NetworkEntityRegistryDomain::Components,
                [component_only, shared],
            )
            .unwrap();
        let component_id = registry.id_for(component_only).unwrap();
        let shared_id = registry.id_for(shared).unwrap();
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [script_only, shared])
            .unwrap();
        let script_id = registry.id_for(script_only).unwrap();
        assert_eq!(registry.id_for(component_only), Some(component_id));
        assert_eq!(registry.id_for(shared), Some(shared_id));
        assert_eq!(registry.len(), 3);

        registry
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [])
            .unwrap();
        assert_eq!(registry.id_for(component_only), None);
        assert_eq!(registry.id_for(shared), Some(shared_id));
        assert_eq!(registry.id_for(script_only), Some(script_id));

        registry
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [shared])
            .unwrap();
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [])
            .unwrap();
        assert_eq!(registry.id_for(shared), Some(shared_id));
        assert_eq!(registry.id_for(script_only), None);
        assert!(registry.domain_contains(NetworkEntityRegistryDomain::Components, shared));
        assert!(!registry.domain_contains(NetworkEntityRegistryDomain::EcsIr, shared));

        registry
            .reconcile_domain(NetworkEntityRegistryDomain::Components, [])
            .unwrap();
        assert!(registry.is_empty());
        registry
            .reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [shared])
            .unwrap();
        let replacement_id = registry.id_for(shared).unwrap();
        assert!(replacement_id.get() > script_id.get());
        assert!(replacement_id.get() > shared_id.get());
    }

    #[test]
    fn registry_domain_reconciliation_is_atomic_at_union_capacity() {
        let component_entities = (0..MAX_ACTIVE_NETWORK_ENTITIES)
            .map(|index| Entity::new(index as u32, 1))
            .collect::<Vec<_>>();
        let overflow = Entity::new(MAX_ACTIVE_NETWORK_ENTITIES as u32, 1);
        let mut registry = NetworkEntityRegistry::new();
        registry
            .reconcile_domain(
                NetworkEntityRegistryDomain::Components,
                component_entities.iter().copied(),
            )
            .unwrap();
        let first_id = registry.id_for(component_entities[0]);

        assert_eq!(
            registry.reconcile_domain(NetworkEntityRegistryDomain::EcsIr, [overflow]),
            Err(NetworkEntityError::ActiveEntityLimit)
        );
        assert_eq!(registry.len(), MAX_ACTIVE_NETWORK_ENTITIES);
        assert_eq!(registry.id_for(component_entities[0]), first_id);
        assert_eq!(registry.id_for(overflow), None);
        assert!(registry
            .domain_entities(NetworkEntityRegistryDomain::EcsIr)
            .is_empty());
    }

    #[test]
    fn mappings_reject_duplicate_network_and_local_identities() {
        let peer = ConnectionId(7);
        let id = NetworkEntityId::new(1).unwrap();
        let mut mappings = NetworkEntityMappings::new();
        let first = Entity::new(1, 1);
        let second = Entity::new(2, 1);
        mappings
            .insert(peer, id, first, InboundEntityDomain::Components)
            .unwrap();

        assert!(matches!(
            mappings.insert(peer, id, second, InboundEntityDomain::Components),
            Err(NetworkEntityError::DuplicateNetworkIdentity { .. })
        ));
        assert!(matches!(
            mappings.insert(
                peer,
                NetworkEntityId::new(2).unwrap(),
                first,
                InboundEntityDomain::Components,
            ),
            Err(NetworkEntityError::DuplicateLocalEntity { .. })
        ));
    }

    #[test]
    fn normal_insert_rejects_local_entity_owned_by_another_peer() {
        let first_peer = ConnectionId(7);
        let second_peer = ConnectionId(8);
        let first_id = NetworkEntityId::new(1).unwrap();
        let second_id = NetworkEntityId::new(2).unwrap();
        let entity = Entity::new(1, 1);
        let mut mappings = NetworkEntityMappings::new();
        mappings
            .insert(
                first_peer,
                first_id,
                entity,
                InboundEntityDomain::Components,
            )
            .unwrap();
        assert_eq!(
            mappings.insert(
                second_peer,
                second_id,
                entity,
                InboundEntityDomain::Components,
            ),
            Err(NetworkEntityError::DuplicateLocalEntity {
                peer: first_peer,
                entity,
            })
        );
        assert_eq!(mappings.len(), 1);
        assert!(mappings.pairs(second_peer).is_empty());
    }

    #[test]
    fn shared_local_insert_maps_two_server_peers_and_peer_clear_is_isolated() {
        let first_peer = ConnectionId(7);
        let second_peer = ConnectionId(8);
        let first_id = NetworkEntityId::new(1).unwrap();
        let second_id = NetworkEntityId::new(2).unwrap();
        let entity = Entity::new(1, 1);
        let mut mappings = NetworkEntityMappings::new();
        mappings
            .insert_shared_local(1, first_peer, first_id, entity)
            .unwrap();
        mappings
            .insert_shared_local(1, second_peer, second_id, entity)
            .unwrap();
        assert_eq!(mappings.len(), 2);
        assert_eq!(mappings.network_id(first_peer, entity), Some(first_id));
        assert_eq!(mappings.network_id(second_peer, entity), Some(second_id));
        assert_eq!(mappings.resolve(first_peer, first_id), Some(entity));
        assert_eq!(mappings.resolve(second_peer, second_id), Some(entity));
        assert_eq!(mappings.clear_shared_local_peer(first_peer), vec![entity]);
        assert_eq!(mappings.resolve(first_peer, first_id), None);
        assert_eq!(mappings.resolve(second_peer, second_id), Some(entity));
        assert_eq!(mappings.len(), 1);
        assert_eq!(
            mappings.remove_shared_local_entity(second_peer, entity),
            Ok(Some(second_id))
        );
        assert!(mappings.is_empty());
        assert!(mappings.owners_by_local.is_empty());
    }

    #[test]
    fn mapping_snapshots_are_sorted_by_network_identity() {
        let peer = ConnectionId(7);
        let mut mappings = NetworkEntityMappings::new();
        mappings
            .insert(
                peer,
                NetworkEntityId::new(9).unwrap(),
                Entity::new(1, 1),
                InboundEntityDomain::Components,
            )
            .unwrap();
        mappings
            .insert(
                peer,
                NetworkEntityId::new(2).unwrap(),
                Entity::new(2, 1),
                InboundEntityDomain::Components,
            )
            .unwrap();

        assert_eq!(
            mappings
                .pairs(peer)
                .into_iter()
                .map(|(network_id, _)| network_id.get())
                .collect::<Vec<_>>(),
            vec![2, 9]
        );
    }

    #[test]
    fn peer_snapshots_are_sorted_and_include_reserved_mappings() {
        let low = ConnectionId(2);
        let high = ConnectionId(9);
        let mut mappings = NetworkEntityMappings::new();
        mappings
            .reserve(
                high,
                NetworkEntityId::new(1).unwrap(),
                Entity::new(1, 1),
                InboundEntityDomain::Components,
            )
            .unwrap();
        mappings
            .insert(
                low,
                NetworkEntityId::new(2).unwrap(),
                Entity::new(2, 1),
                InboundEntityDomain::Components,
            )
            .unwrap();

        assert_eq!(mappings.peers(), vec![low, high]);
    }

    #[test]
    fn inbound_domains_share_one_physical_entity_in_both_spawn_orders() {
        let peer = ConnectionId(11);
        let network_id = NetworkEntityId::new(17).unwrap();
        let entity = Entity::new(3, 1);
        for (first, second) in [
            (InboundEntityDomain::Components, InboundEntityDomain::EcsIr),
            (InboundEntityDomain::EcsIr, InboundEntityDomain::Components),
        ] {
            let mut mappings = NetworkEntityMappings::new();
            mappings.insert(peer, network_id, entity, first).unwrap();
            mappings.insert(peer, network_id, entity, second).unwrap();

            assert_eq!(mappings.resolve_inbound(peer, network_id), Ok(Some(entity)));
            assert_eq!(
                mappings.inbound_state(peer, network_id, first),
                Ok(Some(InboundEntityLeaseState::Active))
            );
            assert_eq!(
                mappings.inbound_state(peer, network_id, second),
                Ok(Some(InboundEntityLeaseState::Active))
            );
            assert_eq!(mappings.len(), 1);
            assert_eq!(mappings.peer_len(peer), 1);
            assert!(matches!(
                mappings.insert(peer, network_id, entity, first),
                Err(NetworkEntityError::DuplicateInboundDomain { domain, .. }) if domain == first
            ));
        }
    }

    #[test]
    fn inbound_domains_remove_the_physical_mapping_only_on_the_last_despawn() {
        let peer = ConnectionId(12);
        let network_id = NetworkEntityId::new(18).unwrap();
        let entity = Entity::new(4, 1);
        for (first, second) in [
            (InboundEntityDomain::Components, InboundEntityDomain::EcsIr),
            (InboundEntityDomain::EcsIr, InboundEntityDomain::Components),
        ] {
            let mut mappings = NetworkEntityMappings::new();
            mappings.insert(peer, network_id, entity, first).unwrap();
            mappings.insert(peer, network_id, entity, second).unwrap();

            let first_release = mappings.release_inbound(peer, network_id, first).unwrap();
            assert!(!first_release.physical_removed);
            assert_eq!(mappings.resolve_inbound(peer, network_id), Ok(Some(entity)));
            assert_eq!(
                mappings.inbound_state(peer, network_id, second),
                Ok(Some(InboundEntityLeaseState::Active))
            );

            let second_release = mappings.release_inbound(peer, network_id, second).unwrap();
            assert!(second_release.physical_removed);
            assert_eq!(mappings.resolve_inbound(peer, network_id), Ok(None));
            assert!(mappings.is_empty());
        }
    }

    #[test]
    fn rollback_restores_only_its_domain_reservation() {
        let peer = ConnectionId(13);
        let network_id = NetworkEntityId::new(19).unwrap();
        let entity = Entity::new(5, 1);
        let mut mappings = NetworkEntityMappings::new();
        mappings
            .insert(peer, network_id, entity, InboundEntityDomain::Components)
            .unwrap();
        mappings
            .reserve(peer, network_id, entity, InboundEntityDomain::EcsIr)
            .unwrap();
        assert_eq!(
            mappings
                .hydrate_reserved(peer, network_id, InboundEntityDomain::EcsIr)
                .unwrap(),
            Some(entity)
        );
        assert_eq!(
            mappings.restore_reservation(peer, network_id, InboundEntityDomain::EcsIr),
            Ok(true)
        );
        assert_eq!(
            mappings.inbound_state(peer, network_id, InboundEntityDomain::Components),
            Ok(Some(InboundEntityLeaseState::Active))
        );
        assert_eq!(
            mappings.inbound_state(peer, network_id, InboundEntityDomain::EcsIr),
            Ok(Some(InboundEntityLeaseState::Reserved))
        );
        assert_eq!(mappings.len(), 1);
    }

    #[test]
    fn peer_clear_releases_only_the_selected_inbound_domain() {
        let peer = ConnectionId(14);
        let network_id = NetworkEntityId::new(20).unwrap();
        let entity = Entity::new(6, 1);
        let mut mappings = NetworkEntityMappings::new();
        mappings
            .insert(peer, network_id, entity, InboundEntityDomain::Components)
            .unwrap();
        mappings
            .reserve(peer, network_id, entity, InboundEntityDomain::EcsIr)
            .unwrap();

        let releases = mappings
            .clear_inbound_peer(peer, InboundEntityDomain::EcsIr)
            .unwrap();
        assert_eq!(releases.len(), 1);
        assert_eq!(
            releases[0].previous_state,
            InboundEntityLeaseState::Reserved
        );
        assert!(!releases[0].physical_removed);
        assert_eq!(
            mappings.inbound_state(peer, network_id, InboundEntityDomain::Components),
            Ok(Some(InboundEntityLeaseState::Active))
        );
        assert_eq!(
            mappings.inbound_state(peer, network_id, InboundEntityDomain::EcsIr),
            Ok(None)
        );
        assert_eq!(mappings.resolve_inbound(peer, network_id), Ok(Some(entity)));
    }
}
