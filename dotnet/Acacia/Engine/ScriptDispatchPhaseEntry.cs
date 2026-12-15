
namespace Acacia.Engine;

internal readonly record struct ScriptDispatchPhaseEntry(
    ulong GcHandle,
    ulong EntityBits,
    ulong TypeId,
    ScriptDispatchEntryFlags Flags,
    ScriptFixedBlob FixedBlob = default);
