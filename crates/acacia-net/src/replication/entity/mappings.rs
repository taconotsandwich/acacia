use std::collections::HashMap;

use acacia_core::Entity;

use crate::core::net::ConnectionId;

use super::error::NetworkEntityError;
use super::id::NetworkEntityId;
use super::state::{
    EntityMapping, InboundEntityDomain, InboundEntityLeaseState, MappingOwnership, PeerMappings,
};
use super::{
    MAX_NETWORK_ENTITY_MAPPINGS, MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER, MAX_NETWORK_ENTITY_PEERS,
};

pub struct NetworkEntityMappings {
    pub(super) by_peer: HashMap<ConnectionId, PeerMappings>,
    pub(super) owners_by_local: HashMap<Entity, HashMap<ConnectionId, NetworkEntityId>>,
    pub(super) total: usize,
    pub(super) shared_local_registry_instance: Option<u64>,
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

    pub fn inbound_identity(&self, entity: Entity) -> Option<(ConnectionId, NetworkEntityId)> {
        self.owners_by_local
            .get(&entity)?
            .iter()
            .find_map(|(peer, id)| {
                let mapping = self.by_peer.get(peer)?.by_network.get(id)?;
                matches!(mapping.ownership, MappingOwnership::Inbound { active, .. } if active != 0)
                    .then_some((*peer, *id))
            })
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
}
