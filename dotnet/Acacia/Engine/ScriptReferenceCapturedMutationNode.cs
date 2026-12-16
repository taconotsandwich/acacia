using System.Collections.Immutable;

namespace Acacia.Engine;

internal sealed record ScriptReferenceCapturedMutationNode(
    int LocalReferenceId,
    IAcaciaReferenceObject Reference,
    ulong ConcreteTypeId,
    ImmutableArray<byte> FixedBlob,
    ImmutableArray<ScriptReferenceCapturedMutationField> DynamicFields
);
