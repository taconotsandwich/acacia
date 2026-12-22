#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Overrides an int parameter with a blackboard value until the task ends.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Binds an int parameter to a blackboard value.")]
public sealed class BindPoseIntTask : BindPoseParameterTask<BindPoseIntTaskConfig, int>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.bind-int";

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Int;

    private protected override string BlackboardName => Configuration.BlackboardKey;

    private protected override void Write(Animator3D animator, PlaybackOwner owner, int value) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, value);
}
