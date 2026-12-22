#nullable enable

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationBlendSpace2DNodeDescriptor(
    AnimationNodeId Id,
    AnimationParameterId XParameter,
    AnimationParameterId YParameter,
    IReadOnlyList<AnimationBlendSpace2DEntry> Entries
) : AnimationNodeDescriptor(Id, AnimationNodeKind.BlendSpace2D);
