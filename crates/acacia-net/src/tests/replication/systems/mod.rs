use std::collections::HashSet;

use acacia_core::{ComponentTypeId, Entity};

use crate::core::error::NetError;
use crate::replication::acks::{ClientAckCursor, ConnectionAckState};
use crate::replication::entity::NetworkEntityId;
use crate::replication::wire::{
    ComponentRemoval, DeltaEntry, ReplicatedTypeId, ReplicationMessage,
};

use super::client::{send_pending_ack_with, tick_is_newer, tick_is_newest};
use super::server::{PendingUpdate, send_outbound_with};
use super::state::{CacheEntry, ReplicationState};

fn network_id(value: u64) -> NetworkEntityId {
    NetworkEntityId::new(value).unwrap()
}

mod cache;
mod outbound;
mod validation;
