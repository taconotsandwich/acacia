#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationClipNodeDescriptor(
    AnimationNodeId Id,
    AnimationClipSource Clip,
    AnimationParameterId? SpeedParameter
) : AnimationNodeDescriptor(Id, AnimationNodeKind.Clip);
