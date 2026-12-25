#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationClipNodeDescriptor(
    AnimationNodeId Id,
    AnimationClipSource Clip,
    AnimationParameterId? SpeedParameter
) : AnimationNodeDescriptor(Id, AnimationNodeKind.Clip);
