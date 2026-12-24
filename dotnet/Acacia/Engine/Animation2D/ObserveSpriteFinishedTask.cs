#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation2D;

/// <summary>Observes that a sprite animator finished its clip on this frame.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a sprite animator just finished.")]
public sealed class ObserveSpriteFinishedTask : BehaviorTask<ObserveSpriteFinishedTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation2d.observe-finished";

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        ObserveSpriteFinishedTaskConfig config = Configuration;
        return SpriteTasks.TryResolve(context, config.Target, Id, out SpriteAnimator animator)
            ? AnimationTasks.Observe(animator.JustFinished, config.Mode)
            : LayerStatus.Failure;
    }
}
