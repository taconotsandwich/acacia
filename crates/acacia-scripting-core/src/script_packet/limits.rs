use std::fmt;

pub const MAX_PACKET_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_FIXED_BLOB_BYTES: usize = 65_552;
pub const MAX_DYNAMIC_FIELD_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_OWNER_PAYLOAD_BYTES: usize = 12 * 1024 * 1024;
pub const MAX_TEXT_BYTES: usize = 4 * 1024;
pub const MAX_FETCH_QUERIES: usize = 4_096;
pub const MAX_MUTATION_PATCHES: usize = 4_096;
pub const MAX_ADOPTED_NODES: usize = 16_384;
pub const MAX_NODE_FIELDS: usize = 65_535;
pub const MAX_RESOLVED_REFERENCE_OCCURRENCES: usize = 65_535;
pub const MAX_PHASE_ENTRIES: usize = 65_535;
pub const MAX_COLLECTION_ELEMENTS: usize = 1_048_576;
pub const MAX_ACTIVE_TRANSACTIONS_PER_WORLD: usize = 64;
pub const MAX_ACTIVE_TRANSACTIONS_PER_TABLE_OR_SOURCE: usize = 1;
pub const MAX_STAGED_TRANSACTION_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_STAGED_WORLD_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitKind {
    PacketBytes,
    FixedBlobBytes,
    DynamicFieldBytes,
    OwnerPayloadBytes,
    TextBytes,
    FetchQueries,
    MutationPatches,
    AdoptedNodes,
    NodeFields,
    ResolvedReferenceOccurrences,
    PhaseEntries,
    CollectionElements,
    ActiveTransactionsPerWorld,
    ActiveTransactionsPerTableOrSource,
    StagedTransactionBytes,
    StagedWorldBytes,
}

impl LimitKind {
    pub const fn maximum(self) -> usize {
        match self {
            Self::PacketBytes => MAX_PACKET_BYTES,
            Self::FixedBlobBytes => MAX_FIXED_BLOB_BYTES,
            Self::DynamicFieldBytes => MAX_DYNAMIC_FIELD_BYTES,
            Self::OwnerPayloadBytes => MAX_OWNER_PAYLOAD_BYTES,
            Self::TextBytes => MAX_TEXT_BYTES,
            Self::FetchQueries => MAX_FETCH_QUERIES,
            Self::MutationPatches => MAX_MUTATION_PATCHES,
            Self::AdoptedNodes => MAX_ADOPTED_NODES,
            Self::NodeFields => MAX_NODE_FIELDS,
            Self::ResolvedReferenceOccurrences => MAX_RESOLVED_REFERENCE_OCCURRENCES,
            Self::PhaseEntries => MAX_PHASE_ENTRIES,
            Self::CollectionElements => MAX_COLLECTION_ELEMENTS,
            Self::ActiveTransactionsPerWorld => MAX_ACTIVE_TRANSACTIONS_PER_WORLD,
            Self::ActiveTransactionsPerTableOrSource => MAX_ACTIVE_TRANSACTIONS_PER_TABLE_OR_SOURCE,
            Self::StagedTransactionBytes => MAX_STAGED_TRANSACTION_BYTES,
            Self::StagedWorldBytes => MAX_STAGED_WORLD_BYTES,
        }
    }
}

impl fmt::Display for LimitKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::PacketBytes => "packet bytes",
            Self::FixedBlobBytes => "fixed blob bytes",
            Self::DynamicFieldBytes => "dynamic field bytes",
            Self::OwnerPayloadBytes => "owner payload bytes",
            Self::TextBytes => "UTF-8 text bytes",
            Self::FetchQueries => "fetch queries",
            Self::MutationPatches => "mutation patches",
            Self::AdoptedNodes => "adopted nodes",
            Self::NodeFields => "adoption node fields",
            Self::ResolvedReferenceOccurrences => "resolved reference occurrences",
            Self::PhaseEntries => "phase entries",
            Self::CollectionElements => "collection elements",
            Self::ActiveTransactionsPerWorld => "active transactions per world",
            Self::ActiveTransactionsPerTableOrSource => "active transactions per table or source",
            Self::StagedTransactionBytes => "staged transaction bytes",
            Self::StagedWorldBytes => "staged world bytes",
        };
        formatter.write_str(name)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LimitError {
    pub kind: LimitKind,
    pub actual: usize,
    pub maximum: usize,
}

impl fmt::Display for LimitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} limit exceeded: {} is greater than {}",
            self.kind, self.actual, self.maximum
        )
    }
}

impl std::error::Error for LimitError {}

pub fn ensure_limit(kind: LimitKind, actual: usize) -> Result<(), LimitError> {
    let maximum = kind.maximum();
    if actual > maximum {
        return Err(LimitError {
            kind,
            actual,
            maximum,
        });
    }
    Ok(())
}

pub fn ensure_packet_bytes(actual: usize) -> Result<(), LimitError> {
    ensure_limit(LimitKind::PacketBytes, actual)
}

pub fn ensure_fixed_blob_bytes(actual: usize) -> Result<(), LimitError> {
    ensure_limit(LimitKind::FixedBlobBytes, actual)
}

pub fn ensure_dynamic_field_bytes(actual: usize) -> Result<(), LimitError> {
    ensure_limit(LimitKind::DynamicFieldBytes, actual)
}

pub fn ensure_owner_payload_bytes(actual: usize) -> Result<(), LimitError> {
    ensure_limit(LimitKind::OwnerPayloadBytes, actual)
}

pub fn ensure_text_bytes(actual: usize) -> Result<(), LimitError> {
    ensure_limit(LimitKind::TextBytes, actual)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_limit_accepts_its_boundary_and_rejects_the_next_value() {
        let kinds = [
            LimitKind::PacketBytes,
            LimitKind::FixedBlobBytes,
            LimitKind::DynamicFieldBytes,
            LimitKind::OwnerPayloadBytes,
            LimitKind::TextBytes,
            LimitKind::FetchQueries,
            LimitKind::MutationPatches,
            LimitKind::AdoptedNodes,
            LimitKind::NodeFields,
            LimitKind::ResolvedReferenceOccurrences,
            LimitKind::PhaseEntries,
            LimitKind::CollectionElements,
            LimitKind::ActiveTransactionsPerWorld,
            LimitKind::ActiveTransactionsPerTableOrSource,
            LimitKind::StagedTransactionBytes,
            LimitKind::StagedWorldBytes,
        ];

        for kind in kinds {
            let maximum = kind.maximum();
            assert_eq!(ensure_limit(kind, maximum), Ok(()));
            assert_eq!(
                ensure_limit(kind, maximum + 1),
                Err(LimitError {
                    kind,
                    actual: maximum + 1,
                    maximum,
                })
            );
        }
    }
}
