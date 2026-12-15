
namespace Acacia.Engine;

internal readonly record struct ScriptDispatchPhaseRecord(
    ScriptDispatchPhase Phase,
    uint EntriesOffset,
    uint EntryCount,
    ulong DispatchSerial,
    float DeltaSeconds);
