namespace Acacia.Engine;

internal readonly record struct ScriptFieldPatch(
    uint FieldId,
    ulong ExpectedFieldRevision,
    ScriptMutationPatchFlags Flags,
    ReadOnlyMemory<byte> Value
);
