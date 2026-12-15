
namespace Acacia.Engine;

internal readonly record struct ScriptDispatchLifecycleEntry(
    ulong GcHandle,
    ulong EntityBits,
    ulong TypeId);
