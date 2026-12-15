#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// Observes that a clip the animator is sampling is inside a tag. Animators key tags by name and
/// any clip may carry one later, so a name no clip declares reads as absent rather than as an error.
/// </summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a pose tag is active.")]
public sealed class ObservePoseTagTask : BehaviorTask<ObservePoseTagTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.observe-tag";

    /// <param name="Tag">The tag's name, as the clip declares it.</param>
    /// <param name="Target">The animator to observe.</param>
    /// <param name="Mode">What to do while the signal is absent.</param>
    /// <param name="Graph">The graph whose tags the editor offers; the task never reads it.</param>
    /// <param name="Montage">A montage whose tags the editor also offers; the task never reads it.</param>
    public readonly record struct Config(
        [BehaviorTaskChoices(PoseTaskChoices.Domain, PoseTaskChoices.Tags, nameof(Graph), nameof(Montage))]
        string Tag,
        AnimatorTarget Target = default,
        AnimationObservation Mode = AnimationObservation.Check,
        AssetRef<AnimationGraphAsset> Graph = default,
        AssetRef<MontageAsset> Montage = default);

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        Config config = Configuration;
        if (!PoseTasks.TryResolve(context, config.Target, Id, out Animator3D animator))
            return LayerStatus.Failure;
        try
        {
            return AnimationTasks.Observe(animator.IsTagActive(new AnimationTag(config.Tag)), config.Mode);
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}
