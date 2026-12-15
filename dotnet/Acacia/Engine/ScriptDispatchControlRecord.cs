namespace Acacia.Engine;

internal readonly record struct ScriptDispatchControlRecord(
    ScriptDispatchControlKind Kind,
    uint EntriesOffset,
    uint EntryCount,
    ulong DispatchSerial,
    ulong ContextEntityBits
);
