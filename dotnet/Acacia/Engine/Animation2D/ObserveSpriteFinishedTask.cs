#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation2D;

/// <summary>Observes that a sprite animator finished its clip on this frame.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a sprite animator just finished.")]
public sealed class ObserveSpriteFinishedTask : BehaviorTask<ObserveSpriteFinishedTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation2d.observe-finished";

    /// <param name="Target">The animator to observe.</param>
    /// <param name="Mode">What to do while the signal is absent.</param>
    public readonly record struct Config(
        AnimatorTarget Target = default,
        AnimationObservation Mode = AnimationObservation.Check
    );

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        Config config = Configuration;
        return SpriteTasks.TryResolve(context, config.Target, Id, out Animator2D animator)
            ? AnimationTasks.Observe(animator.JustFinished, config.Mode)
            : LayerStatus.Failure;
    }
}
