
namespace Acacia.Engine;

internal readonly record struct ScriptAdoptionIdentityRecord(
    uint LocalId,
    ulong TableOwnerId,
    ulong ReferenceId,
    ulong TypeId,
    ulong LayoutId);
