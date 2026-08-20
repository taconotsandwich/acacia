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
