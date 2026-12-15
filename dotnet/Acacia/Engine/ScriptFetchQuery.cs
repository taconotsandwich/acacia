namespace Acacia.Engine;

internal readonly record struct ScriptFetchQuery(
    ScriptOwnerKey Owner,
    ulong KnownOwnerRevision,
    uint FieldIdsOffset,
    ushort FieldCount,
    ScriptFetchFlags Flags
);
