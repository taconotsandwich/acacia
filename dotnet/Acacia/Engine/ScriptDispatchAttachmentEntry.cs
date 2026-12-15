namespace Acacia.Engine;

internal readonly record struct ScriptDispatchAttachmentEntry(
    ulong GcHandle,
    ulong EntityBits,
    ulong TypeId,
    ulong AttachmentIdentity,
    byte Enabled,
    ScriptFixedBlob FixedBlob = default
);
