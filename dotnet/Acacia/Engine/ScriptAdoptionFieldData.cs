namespace Acacia.Engine;

internal sealed record ScriptAdoptionFieldData(
    uint FieldId,
    uint Flags,
    ReadOnlyMemory<byte> Data);
