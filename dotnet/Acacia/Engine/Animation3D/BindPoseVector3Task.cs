#nullable enable

using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Overrides a vector parameter with a blackboard value until the task ends.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Binds a vector parameter to a blackboard value.")]
public sealed class BindPoseVector3Task : BindPoseParameterTask<BindPoseVector3TaskConfig, Vector3>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.bind-vector3";

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Vector3;

    private protected override string BlackboardName => Configuration.BlackboardKey;

    private protected override void Write(Animator3D animator, PlaybackOwner owner, Vector3 value) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, value);
}
