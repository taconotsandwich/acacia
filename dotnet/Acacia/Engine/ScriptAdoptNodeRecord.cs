namespace Acacia.Engine;

internal readonly record struct ScriptAdoptNodeRecord(
    uint LocalId,
    uint DynamicStart,
    ulong ConcreteTypeId,
    ulong ExpectedLayoutId,
    uint FixedOffset,
    uint FixedLength,
    uint DynamicCount
);
