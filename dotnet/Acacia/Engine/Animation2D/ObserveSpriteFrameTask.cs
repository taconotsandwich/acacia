#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation2D;

/// <summary>Observes that a sprite animator shows a given frame.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a sprite animator shows a frame.")]
public sealed class ObserveSpriteFrameTask : BehaviorTask<ObserveSpriteFrameTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation2d.observe-frame";

    /// <param name="Frame">The frame index to look for.</param>
    /// <param name="Target">The animator to observe.</param>
    /// <param name="Mode">What to do while the signal is absent.</param>
    public readonly record struct Config(
        int Frame,
        AnimatorTarget Target = default,
        AnimationObservation Mode = AnimationObservation.Check
    );

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        Config config = Configuration;
        return SpriteTasks.TryResolve(context, config.Target, Id, out Animator2D animator)
            ? AnimationTasks.Observe(animator.CurrentFrame == config.Frame, config.Mode)
            : LayerStatus.Failure;
    }
}
