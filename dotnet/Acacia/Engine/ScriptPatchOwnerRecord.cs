
namespace Acacia.Engine;

internal readonly record struct ScriptPatchOwnerRecord(
    ScriptOwnerKey Owner,
    ulong ExpectedOwnerRevision,
    uint PatchesOffset,
    uint PatchCount);
