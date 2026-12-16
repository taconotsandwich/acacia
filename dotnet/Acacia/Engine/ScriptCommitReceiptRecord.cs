namespace Acacia.Engine;

internal readonly record struct ScriptCommitReceiptRecord(
    ulong OwnerRevision,
    ulong FixedRevision,
    ulong GraphRevision,
    ulong TableOwnerId,
    uint AdoptedCount,
    uint RetiredCount,
    ulong TerminalDigest
);
