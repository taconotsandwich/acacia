#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Sets an int parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets an int parameter on an Animator3D.")]
public sealed class SetPoseIntTask : SetPoseParameterTask<SetPoseIntTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-int";

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Int;

    private protected override PoseParameterScope Scope => Configuration.Scope;

    private protected override void Write(Animator3D animator) =>
        animator.SetIntByName(Configuration.Parameter, Configuration.Value);

    private protected override void Write(Animator3D animator, PlaybackOwner owner) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, Configuration.Value);
}
