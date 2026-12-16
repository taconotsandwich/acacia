#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Overrides an int parameter with a blackboard value until the task ends.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Binds an int parameter to a blackboard value.")]
public sealed class BindPoseIntTask : BindPoseParameterTask<BindPoseIntTask.Config, int>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.bind-int";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="BlackboardKey">The key holding the value.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Graph">The graph whose int parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "int")]
            string Parameter,
        string BlackboardKey,
        AnimatorTarget Target = default,
        AssetRef<AnimationGraphAsset> Graph = default
    ) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Int;

    private protected override string BlackboardKey => Configuration.BlackboardKey;

    private protected override void Write(Animator3D animator, PlaybackOwner owner, int value) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, value);
}
