#nullable enable

using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Sets a vector parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets a vector parameter on an Animator3D.")]
public sealed class SetPoseVector3Task : SetPoseParameterTask<SetPoseVector3TaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-vector3";

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Vector3;

    private protected override PoseParameterScope Scope => Configuration.Scope;

    private Vector3 Value => new(Configuration.X, Configuration.Y, Configuration.Z);

    private protected override void Write(Animator3D animator)
    {
        AnimationGraph.RequireFinite(Value, nameof(Value));
        animator.SetVector3ByName(Configuration.Parameter, Value);
    }

    private protected override void Write(Animator3D animator, PlaybackOwner owner) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, Value);
}
