using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

internal sealed record ScriptAdoptionNodeData(
    uint LocalId,
    ulong ConcreteTypeId,
    ulong ExpectedLayoutId,
    ReadOnlyMemory<byte> FixedBytes,
    IReadOnlyList<ScriptAdoptionFieldData> DynamicFields,
    IAcaciaReferenceObject Reference
);
