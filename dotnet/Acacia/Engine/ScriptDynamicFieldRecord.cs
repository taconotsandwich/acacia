namespace Acacia.Engine;

internal readonly record struct ScriptDynamicFieldRecord(
    uint FieldId,
    ScriptDynamicEncoding Encoding,
    ScriptDynamicFieldFlags Flags,
    ulong FieldRevision,
    uint DataOffset,
    uint DataLength
);
