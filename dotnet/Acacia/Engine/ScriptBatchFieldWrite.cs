namespace Acacia.Engine;

internal readonly record struct ScriptBatchFieldWrite(
    uint FieldId,
    int FixedOffset,
    ReadOnlyMemory<byte> Value);
