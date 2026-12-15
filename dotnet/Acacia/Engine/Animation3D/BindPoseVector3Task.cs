#nullable enable

using System.Numerics;
using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Overrides a vector parameter with a blackboard value until the task ends.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Binds a vector parameter to a blackboard value.")]
public sealed class BindPoseVector3Task : BindPoseParameterTask<BindPoseVector3Task.Config, Vector3>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.bind-vector3";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="BlackboardKey">The key holding the value.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Graph">The graph whose vector3 parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "vector3")]
            string Parameter,
        string BlackboardKey,
        AnimatorTarget Target = default,
        AssetRef<AnimationGraphAsset> Graph = default
    ) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Vector3;

    private protected override string BlackboardKey => Configuration.BlackboardKey;

    private protected override void Write(Animator3D animator, PlaybackOwner owner, Vector3 value) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, value);
}
