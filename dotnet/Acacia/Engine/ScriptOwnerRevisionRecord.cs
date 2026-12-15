namespace Acacia.Engine;

internal readonly record struct ScriptOwnerRevisionRecord(
    ScriptOwnerKey Owner,
    ulong OwnerRevision,
    ulong FixedRevision,
    ulong GraphRevision,
    uint PatchResultsOffset,
    uint PatchResultCount
);
