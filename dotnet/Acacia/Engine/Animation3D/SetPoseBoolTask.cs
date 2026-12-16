#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Sets a bool parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets a bool parameter on an Animator3D.")]
public sealed class SetPoseBoolTask : SetPoseParameterTask<SetPoseBoolTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-bool";

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Bool;

    private protected override PoseParameterScope Scope => Configuration.Scope;

    private protected override void Write(Animator3D animator) =>
        animator.SetBoolByName(Configuration.Parameter, Configuration.Value);

    private protected override void Write(Animator3D animator, PlaybackOwner owner) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, Configuration.Value);
}
