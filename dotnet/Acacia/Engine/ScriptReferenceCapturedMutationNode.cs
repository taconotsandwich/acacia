using System.Collections.Immutable;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

internal sealed record ScriptReferenceCapturedMutationNode(
    int LocalReferenceId,
    IAcaciaReferenceObject Reference,
    ulong ConcreteTypeId,
    ImmutableArray<byte> FixedBlob,
    ImmutableArray<ScriptReferenceCapturedMutationField> DynamicFields
);
