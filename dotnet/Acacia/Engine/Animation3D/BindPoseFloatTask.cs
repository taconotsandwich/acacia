#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Overrides a float parameter with a blackboard value until the task ends.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Binds a float parameter to a blackboard value.")]
public sealed class BindPoseFloatTask : BindPoseParameterTask<BindPoseFloatTaskConfig, float>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.bind-float";

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Float;

    private protected override string BlackboardName => Configuration.BlackboardKey;

    private protected override void Write(Animator3D animator, PlaybackOwner owner, float value) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, value);
}
