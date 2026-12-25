#nullable enable

using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationSelectNodeDescriptor(
    AnimationNodeId Id,
    AnimationParameterId ConditionParameter,
    IReadOnlyList<AnimationNodeId> Branches
) : AnimationNodeDescriptor(Id, AnimationNodeKind.Select);
