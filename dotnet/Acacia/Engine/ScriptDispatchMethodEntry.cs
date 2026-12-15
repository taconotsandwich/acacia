namespace Acacia.Engine;

internal readonly record struct ScriptDispatchMethodEntry(
    ulong GcHandle,
    ulong EntityBits,
    ulong TypeId,
    ulong AttachmentIdentity,
    ulong MethodId,
    uint ArgumentsOffset,
    uint ArgumentsLength
);
