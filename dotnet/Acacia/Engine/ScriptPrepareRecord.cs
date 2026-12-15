
namespace Acacia.Engine;

internal readonly record struct ScriptPrepareRecord(
    ScriptOwnerKey Owner,
    ulong ExpectedOwnerRevision,
    ulong ExpectedGraphRevision,
    ulong ExternalTableOwnerId,
    uint PatchesOffset,
    uint PatchCount,
    uint NodesOffset,
    uint NodeCount,
    uint NodeFieldsOffset,
    uint NodeFieldCount);
