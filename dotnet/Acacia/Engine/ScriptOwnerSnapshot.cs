
namespace Acacia.Engine;

internal readonly record struct ScriptOwnerSnapshot(
    ScriptOwnerKey Owner,
    ulong OwnerRevision,
    ulong FixedRevision,
    ulong GraphRevision,
    uint FixedOffset,
    uint FixedLength,
    uint DynamicOffset,
    uint DynamicCount,
    uint ReferencesOffset,
    uint ReferenceCount,
    uint CanonicalNameOffset,
    uint CanonicalNameLength);
