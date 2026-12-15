
namespace Acacia.Engine;

internal readonly record struct ScriptResolvedReferenceRecord(
    uint OccurrenceId,
    uint FieldId,
    uint WireOffset,
    ScriptResolvedReferenceRole Role,
    ScriptResolvedReferenceFlags Flags,
    ulong ReferenceId,
    ulong TableOwnerId,
    ulong TypeId,
    ulong LayoutId,
    ulong GcHandle,
    uint CanonicalNameOffset,
    uint CanonicalNameLength);
