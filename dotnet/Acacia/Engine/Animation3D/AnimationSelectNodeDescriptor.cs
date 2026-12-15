#nullable enable

namespace Acacia.Engine.Animation3D;

public sealed record AnimationSelectNodeDescriptor(
    AnimationNodeId Id,
    AnimationParameterId ConditionParameter,
    IReadOnlyList<AnimationNodeId> Branches
) : AnimationNodeDescriptor(Id, AnimationNodeKind.Select);
