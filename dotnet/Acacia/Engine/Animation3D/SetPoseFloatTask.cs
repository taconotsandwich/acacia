#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Sets a float parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets a float parameter on an Animator3D.")]
public sealed class SetPoseFloatTask : SetPoseParameterTask<SetPoseFloatTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-float";

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Float;

    private protected override PoseParameterScope Scope => Configuration.Scope;

    private protected override void Write(Animator3D animator)
    {
        AnimationGraph.RequireFinite(Configuration.Value, nameof(SetPoseFloatTaskConfig.Value));
        animator.SetFloatByName(Configuration.Parameter, Configuration.Value);
    }

    private protected override void Write(Animator3D animator, PlaybackOwner owner) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, Configuration.Value);
}
