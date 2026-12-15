using System.Collections.Immutable;

namespace Acacia.Engine;

internal sealed class ScriptReferenceCapturedMutation
{
    internal ScriptReferenceCapturedMutation(
        ulong entityBits,
        ulong requiredTableOwnerId,
        ulong externalTableOwnerId,
        ImmutableArray<ScriptReferenceCapturedPatch> patches,
        ImmutableArray<ScriptReferenceCapturedMutationNode> nodes
    )
    {
        EntityBits = entityBits;
        RequiredTableOwnerId = requiredTableOwnerId;
        ExternalTableOwnerId = externalTableOwnerId;
        Patches = patches;
        Nodes = nodes;
    }

    internal ulong EntityBits { get; }

    internal ulong RequiredTableOwnerId { get; }

    internal ulong ExternalTableOwnerId { get; }

    internal ImmutableArray<ScriptReferenceCapturedPatch> Patches { get; }

    internal ImmutableArray<ScriptReferenceCapturedMutationNode> Nodes { get; }
}
