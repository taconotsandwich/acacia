use super::{ConnectionId, Entity, InterestTracker, InterestVisibility, Vec3};
use crate::core::error::NetError;

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum InterestError {
    #[error("interest controls require the active server authority")]
    NotAuthority,
    #[error("interest tracking is not installed")]
    Unavailable,
    #[error("client is not registered for interest tracking")]
    UnknownClient,
    #[error("interest coordinates must be finite and radius must span at most 16 grid cells")]
    InvalidView,
    #[error("entity is not tracked for interest")]
    UnknownEntity,
    #[error("interest entity limit exceeded")]
    EntityLimit,
}

impl InterestError {
    pub(crate) fn into_net_error(self) -> NetError {
        match self {
            InterestError::NotAuthority => NetError::Conflict,
            InterestError::UnknownClient => NetError::NotConnected,
            InterestError::EntityLimit => NetError::Backpressure,
            InterestError::Unavailable | InterestError::InvalidView | InterestError::UnknownEntity => {
                NetError::Transport(self.to_string())
            }
        }
    }
}

impl InterestTracker {
    pub(crate) fn synchronize_peers(&mut self, generation: u64, peers: &[ConnectionId]) {
        if self.bridge_generation.is_some_and(|previous| previous != generation) {
            let clients: Vec<_> = self.client_sets.keys().copied().collect();
            for client in clients {
                self.remove_client(client);
            }
        }
        self.bridge_generation = Some(generation);
        let departed: Vec<_> = self
            .client_sets
            .keys()
            .copied()
            .filter(|peer| !peers.contains(peer))
            .collect();
        for peer in departed {
            self.remove_client(peer);
        }
        for &peer in peers {
            if !self.has_client(peer) {
                self.add_client(peer);
                self.set_view(peer, None).expect("newly registered client");
            }
        }
    }

    /// Select a spatial view, or `None` for explicit subscriptions only.
    pub fn set_view(&mut self, client: ConnectionId, view: Option<(Vec3, f32)>) -> Result<(), InterestError> {
        if !self.has_client(client) {
            return Err(InterestError::UnknownClient);
        }
        if let Some((origin, radius)) = view {
            if !origin.is_finite() || !radius.is_finite() || radius < 0.0 || radius > self.config.cell_size * 16.0 {
                return Err(InterestError::InvalidView);
            }
            self.view_origins.insert(client, origin);
        } else {
            self.view_origins.remove(&client);
        }
        self.client_radii.insert(client, view.map(|(_, radius)| radius));
        Ok(())
    }

    /// Remove the spatial view, so the client receives explicit subscriptions only.
    pub fn set_explicit(&mut self, client: ConnectionId) -> Result<(), InterestError> {
        self.set_view(client, None)
    }

    /// Add or remove an explicit subscription. Ownership and custom rules still apply.
    pub fn subscribe(&mut self, client: ConnectionId, entity: Entity, subscribed: bool) -> Result<(), InterestError> {
        if !self.has_client(client) {
            return Err(InterestError::UnknownClient);
        }
        if !self.rules.entity_rules.contains_key(&entity) && !self.grid.contains(entity) {
            return Err(InterestError::UnknownEntity);
        }
        let subscriptions = self.subscriptions.entry(client).or_default();
        if subscribed {
            if subscriptions.len() >= crate::replication::MAX_ACTIVE_NETWORK_ENTITIES
                && !subscriptions.contains(&entity)
            {
                return Err(InterestError::EntityLimit);
            }
            subscriptions.insert(entity);
        } else {
            subscriptions.remove(&entity);
        }
        Ok(())
    }

    pub fn track(
        &mut self,
        entity: Entity,
        position: Vec3,
        rule: impl Into<InterestVisibility>,
    ) -> Result<(), InterestError> {
        if !position.is_finite() {
            return Err(InterestError::InvalidView);
        }
        if self.grid.len() >= crate::replication::MAX_ACTIVE_NETWORK_ENTITIES && !self.grid.contains(entity) {
            return Err(InterestError::EntityLimit);
        }
        if self.grid.contains(entity) {
            self.update_position(entity, position);
        } else {
            self.track_entity(entity, position);
        }
        self.rules.set_entity_override(entity, rule);
        Ok(())
    }

    pub(crate) fn tracked_entities(&self) -> std::collections::HashSet<Entity> {
        self.grid
            .entities()
            .chain(self.rules.entity_rules.keys().copied())
            .collect()
    }

    pub(crate) fn synchronize_entities(
        &mut self,
        entities: impl IntoIterator<Item = (Entity, bool, Option<ConnectionId>)>,
    ) {
        for (entity, alive, owner) in entities {
            if !alive {
                self.untrack(entity);
            } else if let Some(owner) = owner {
                self.rules.entity_owner.insert(entity, owner);
            } else {
                self.rules.entity_owner.remove(&entity);
            }
        }
    }
}
