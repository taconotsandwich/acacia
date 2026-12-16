namespace Acacia.Engine;

internal readonly record struct ScriptAdoptFieldRecord(
    uint LocalId,
    uint FieldId,
    uint DataOffset,
    uint DataLength,
    uint Flags
);
