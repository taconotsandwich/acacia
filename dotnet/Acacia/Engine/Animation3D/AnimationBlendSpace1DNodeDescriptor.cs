#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationBlendSpace1DNodeDescriptor(
    AnimationNodeId Id,
    AnimationParameterId Parameter,
    IReadOnlyList<AnimationBlendSpace1DEntry> Entries
) : AnimationNodeDescriptor(Id, AnimationNodeKind.BlendSpace1D);
