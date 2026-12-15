
namespace Acacia.Engine;

internal readonly record struct ScriptRetirementIdentityRecord(
    ulong TableOwnerId,
    ulong ReferenceId,
    ulong TypeId,
    ulong LayoutId,
    ulong GcHandle,
    ScriptRetirementReason Reason);
