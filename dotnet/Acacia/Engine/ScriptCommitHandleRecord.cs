
namespace Acacia.Engine;

internal readonly record struct ScriptCommitHandleRecord(
    uint LocalId,
    uint Flags,
    ulong Handle,
    ulong TableOwnerId,
    ulong ReferenceId,
    ulong TypeId,
    ulong LayoutId);
