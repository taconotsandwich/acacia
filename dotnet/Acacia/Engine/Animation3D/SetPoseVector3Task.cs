#nullable enable

using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Sets a vector parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets a vector parameter on an Animator3D.")]
public sealed class SetPoseVector3Task : SetPoseParameterTask<SetPoseVector3Task.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-vector3";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="X">The value's x.</param>
    /// <param name="Y">The value's y.</param>
    /// <param name="Z">The value's z.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Scope">How long the value lasts.</param>
    /// <param name="Graph">The graph whose vector3 parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "vector3")]
            string Parameter,
        float X,
        float Y,
        float Z,
        AnimatorTarget Target = default,
        PoseParameterScope Scope = PoseParameterScope.Persist,
        AssetRef<AnimationGraphAsset> Graph = default
    ) : IPoseParameterConfig;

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
