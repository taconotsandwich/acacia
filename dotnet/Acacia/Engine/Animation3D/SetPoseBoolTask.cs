#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Sets a bool parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Sets a bool parameter on an Animator3D.")]
public sealed class SetPoseBoolTask : SetPoseParameterTask<SetPoseBoolTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.set-bool";

    /// <param name="Parameter">The parameter's name, as the target's graph declares it.</param>
    /// <param name="Value">The value to write.</param>
    /// <param name="Target">The animator to write to.</param>
    /// <param name="Scope">How long the value lasts.</param>
    /// <param name="Graph">The graph whose bool parameters the editor offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Parameters, nameof(Graph), Filter = "bool")]
            string Parameter,
        bool Value,
        AnimatorTarget Target = default,
        PoseParameterScope Scope = PoseParameterScope.Persist,
        AssetRef<AnimationGraphAsset> Graph = default
    ) : IPoseParameterConfig;

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Bool;

    private protected override PoseParameterScope Scope => Configuration.Scope;

    private protected override void Write(Animator3D animator) =>
        animator.SetBoolByName(Configuration.Parameter, Configuration.Value);

    private protected override void Write(Animator3D animator, PlaybackOwner owner) =>
        animator.SetOwnedByName(owner, Configuration.Parameter, Configuration.Value);
}
