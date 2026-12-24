#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation2D;

/// <summary>Observes that a sprite animator shows a given frame.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a sprite animator shows a frame.")]
public sealed class ObserveSpriteFrameTask : BehaviorTask<ObserveSpriteFrameTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation2d.observe-frame";

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        ObserveSpriteFrameTaskConfig config = Configuration;
        return SpriteTasks.TryResolve(context, config.Target, Id, out SpriteAnimator animator)
            ? AnimationTasks.Observe(animator.CurrentFrame == config.Frame, config.Mode)
            : LayerStatus.Failure;
    }
}
