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
    public readonly record struct Config(
        string Tag,
        AnimatorTarget Target = default,
        AnimationObservation Mode = AnimationObservation.Check);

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

/// <summary>
/// Observes that a montage holds a slot. Animators key slots by name, so a name the graph does not
/// declare reads as an empty slot rather than as an error.
/// </summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a montage holds a slot.")]
public sealed class ObserveMontageSlotTask : BehaviorTask<ObserveMontageSlotTask.Config>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.observe-montage-slot";

    /// <param name="Slot">The slot's name, as the graph declares it.</param>
    /// <param name="Target">The animator to observe.</param>
    /// <param name="Mode">What to do while the signal is absent.</param>
    public readonly record struct Config(
        string Slot,
        AnimatorTarget Target = default,
        AnimationObservation Mode = AnimationObservation.Check);

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        Config config = Configuration;
        if (!PoseTasks.TryResolve(context, config.Target, Id, out Animator3D animator))
            return LayerStatus.Failure;
        try
        {
            return AnimationTasks.Observe(animator.IsSlotActiveByName(config.Slot), config.Mode);
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}
