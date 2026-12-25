#nullable enable
using Acacia.Engine.Animation;
using Acacia.Engine.Input;

namespace Acacia.Engine.Animation3D;

internal sealed record AnimationFullBodyIKNodeDescriptor(
    AnimationNodeId Id,
    AnimationNodeId Input,
    IReadOnlyList<AnimationFullBodyIKEffector> Effectors,
    IReadOnlyList<AnimationFullBodyIKBoneSetting> BoneSettings,
    AnimationFullBodyIKSolverSettings Solver
) : AnimationNodeDescriptor(Id, AnimationNodeKind.FullBodyIK);
