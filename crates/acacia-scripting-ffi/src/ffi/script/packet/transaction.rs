use std::collections::HashMap;

use acacia_core::Resource;
use acacia_scripting_core::script_packet::limits::{
    MAX_ACTIVE_TRANSACTIONS_PER_TABLE_OR_SOURCE, MAX_ACTIVE_TRANSACTIONS_PER_WORLD,
    MAX_STAGED_TRANSACTION_BYTES, MAX_STAGED_WORLD_BYTES,
};
use acacia_scripting_core::script_packet::transaction::{
    PlanDigest, PreparedReferenceTransaction, PreparedTransactionError,
};
use acacia_scripting_core::script_packet::wire::{Digest128, OwnerKey, PacketStatus};
use acacia_scripting_core::{DynamicScriptFields, ReferenceId, ReferencePayload};

use super::decode::{PacketFailure, PacketResult};
use super::owner::{PreparedOwnerRevisionCommit, ScriptOwnerIdentity};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum TransactionLock {
    Table {
        entity_bits: u64,
        table_owner_id: u64,
    },
}

pub(super) struct PreparedScriptSource {
    pub(super) identity: ScriptOwnerIdentity,
    pub(super) attachment_identity: u64,
    pub(super) topology_revision: u64,
    pub(super) previous_payload: ReferencePayload,
    pub(super) staged_dynamic: Option<DynamicScriptFields>,
    pub(super) revisions: PreparedOwnerRevisionCommit,
}

pub(super) enum PreparedSource {
    Script(Box<PreparedScriptSource>),
    Reference { reference_id: ReferenceId },
}

pub(super) struct PreparedEntry {
    pub(super) owner: OwnerKey,
    pub(super) expiry_dispatch_serial: u64,
    pub(super) lock: TransactionLock,
    pub(super) transaction: PreparedReferenceTransaction,
    pub(super) source: PreparedSource,
    pub(super) expected_owner_revision: u64,
    pub(super) expected_graph_revision: u64,
    pub(super) predicted_owner_revision: u64,
    pub(super) predicted_fixed_revision: u64,
    pub(super) created_table: bool,
    pub(super) no_table: bool,
    pub(super) mutation_field_ids: Vec<u32>,
    pub(super) staged_bytes: usize,
}

#[derive(Default)]
pub(super) struct PreparedTransactionRegistry {
    next_id: u64,
    staged_bytes: usize,
    entries: HashMap<u64, PreparedEntry>,
}

impl Resource for PreparedTransactionRegistry {}

impl PreparedTransactionRegistry {
    pub(super) fn has_entity_lock(&self, entity_bits: u64) -> bool {
        self.entries.values().any(|entry| {
            matches!(
                entry.lock,
                TransactionLock::Table {
                    entity_bits: locked_entity,
                    ..
                } if locked_entity == entity_bits
            )
        })
    }

    pub(super) fn insert(&mut self, entry: PreparedEntry) -> PacketResult<u64> {
        if self.entries.len() >= MAX_ACTIVE_TRANSACTIONS_PER_WORLD {
            return Err(PacketFailure::new(
                PacketStatus::LimitExceeded,
                "active script transaction limit is exhausted",
            ));
        }
        if self
            .entries
            .values()
            .filter(|candidate| candidate.lock == entry.lock)
            .count()
            >= MAX_ACTIVE_TRANSACTIONS_PER_TABLE_OR_SOURCE
        {
            return Err(PacketFailure::new(
                PacketStatus::TransactionState,
                "the script reference table or source already has an active transaction",
            ));
        }
        if entry.staged_bytes > MAX_STAGED_TRANSACTION_BYTES {
            return Err(PacketFailure::new(
                PacketStatus::LimitExceeded,
                "prepared script transaction exceeds its staged-byte limit",
            ));
        }
        let next_staged = self
            .staged_bytes
            .checked_add(entry.staged_bytes)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::LimitExceeded, "staged-byte total overflow")
            })?;
        if next_staged > MAX_STAGED_WORLD_BYTES {
            return Err(PacketFailure::new(
                PacketStatus::LimitExceeded,
                "prepared script transactions exceed the world staged-byte limit",
            ));
        }
        let transaction_id = self
            .next_id
            .checked_add(1)
            .filter(|value| *value != 0)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "transaction ID space exhausted")
            })?;
        self.next_id = transaction_id;
        self.staged_bytes = next_staged;
        self.entries.insert(transaction_id, entry);
        Ok(transaction_id)
    }

    pub(super) fn get(&self, transaction_id: u64) -> PacketResult<&PreparedEntry> {
        self.entries.get(&transaction_id).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::TransactionNotFound,
                "prepared script transaction was not found",
            )
        })
    }

    pub(super) fn get_mut(&mut self, transaction_id: u64) -> PacketResult<&mut PreparedEntry> {
        self.entries.get_mut(&transaction_id).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::TransactionNotFound,
                "prepared script transaction was not found",
            )
        })
    }

    pub(super) fn remove(&mut self, transaction_id: u64) -> PacketResult<PreparedEntry> {
        let entry = self.entries.remove(&transaction_id).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::TransactionNotFound,
                "prepared script transaction was not found",
            )
        })?;
        self.staged_bytes = self
            .staged_bytes
            .checked_sub(entry.staged_bytes)
            .expect("prepared transaction staged-byte accounting underflow");
        Ok(entry)
    }

    pub(super) fn restore(&mut self, transaction_id: u64, entry: PreparedEntry) {
        self.staged_bytes = self
            .staged_bytes
            .checked_add(entry.staged_bytes)
            .expect("prepared transaction staged-byte accounting overflow");
        let previous = self.entries.insert(transaction_id, entry);
        assert!(previous.is_none(), "restored transaction ID already exists");
    }

    pub(super) fn abort_serial(&mut self, serial: u64) {
        let removed_bytes = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.expiry_dispatch_serial <= serial)
            .map(|(_, entry)| entry.staged_bytes)
            .sum::<usize>();
        self.entries
            .retain(|_, entry| entry.expiry_dispatch_serial > serial);
        self.staged_bytes = self
            .staged_bytes
            .checked_sub(removed_bytes)
            .expect("expired transaction staged-byte accounting underflow");
    }
}

pub(super) fn require_active_serial(world: &acacia_ecs::World) -> PacketResult<u64> {
    world
        .get_resource::<acacia_scripting_core::managed_dispatch::ActiveManagedDispatchSerial>()
        .map(|serial| serial.get())
        .ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::TransactionState,
                "script transactions require an active managed dispatch callback",
            )
        })
}

pub(super) fn require_entry_serial(entry: &PreparedEntry, active_serial: u64) -> PacketResult<()> {
    if entry.expiry_dispatch_serial != active_serial {
        return Err(PacketFailure::new(
            PacketStatus::TransactionState,
            "prepared script transaction is outside its dispatch callback",
        ));
    }
    Ok(())
}

pub(super) fn digest_to_wire(digest: PlanDigest) -> Digest128 {
    Digest128 {
        low: digest.low(),
        high: digest.high(),
    }
}

pub(super) fn digest_from_wire(digest: Digest128) -> PlanDigest {
    PlanDigest::new(digest.low, digest.high)
}

pub(super) fn staged_bytes(transaction: &PreparedReferenceTransaction) -> PacketResult<usize> {
    let mut total = payload_bytes(transaction.source_payload())?;
    for (_, entry) in transaction.staged_table().iter() {
        total = total
            .checked_add(payload_bytes(entry.payload())?)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::LimitExceeded, "staged-byte total overflow")
            })?;
    }
    total = total
        .checked_add(
            transaction
                .adoptions()
                .len()
                .checked_mul(40)
                .ok_or_else(|| {
                    PacketFailure::new(PacketStatus::LimitExceeded, "adoption byte overflow")
                })?,
        )
        .and_then(|total| {
            transaction
                .retirements()
                .len()
                .checked_mul(48)
                .and_then(|bytes| total.checked_add(bytes))
        })
        .ok_or_else(|| {
            PacketFailure::new(PacketStatus::LimitExceeded, "retirement byte overflow")
        })?;
    Ok(total)
}

fn payload_bytes(payload: &ReferencePayload) -> PacketResult<usize> {
    payload
        .dynamic()
        .iter()
        .try_fold(payload.fixed().len(), |total, (name, value)| {
            total
                .checked_add(name.len())
                .and_then(|total| total.checked_add(value.len()))
                .ok_or_else(|| {
                    PacketFailure::new(PacketStatus::LimitExceeded, "owner payload byte overflow")
                })
        })
}

pub(super) fn map_transaction_error(error: PreparedTransactionError) -> PacketFailure {
    let status = match error {
        PreparedTransactionError::PlanDigestMismatch
        | PreparedTransactionError::RetirementDigestMismatch
        | PreparedTransactionError::RetirementCountMismatch { .. }
        | PreparedTransactionError::PlanAlreadyFetched
        | PreparedTransactionError::PlanNotFetched
        | PreparedTransactionError::PlanNotReady => PacketStatus::TransactionState,
        PreparedTransactionError::HandleCountMismatch { .. }
        | PreparedTransactionError::InvalidAdoptionHandle { .. }
        | PreparedTransactionError::AdoptionIdentityMismatch { .. }
        | PreparedTransactionError::HandleAlreadyInstalled { .. } => PacketStatus::HandleRejected,
        PreparedTransactionError::DigestLengthOutOfRange(_) => PacketStatus::LimitExceeded,
        _ => PacketStatus::InvalidPacket,
    };
    PacketFailure::new(status, error.to_string())
}
