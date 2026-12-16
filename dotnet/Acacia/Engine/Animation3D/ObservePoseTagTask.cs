#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// Observes that a clip the animator is sampling is inside a tag. Animators key tags by name and
/// any clip may carry one later, so a name no clip declares reads as absent rather than as an error.
/// </summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a pose tag is active.")]
public sealed class ObservePoseTagTask : BehaviorTask<ObservePoseTagTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.observe-tag";

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        ObservePoseTagTaskConfig config = Configuration;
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
