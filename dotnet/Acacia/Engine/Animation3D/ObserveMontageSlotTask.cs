#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// Observes that a montage holds a slot. Animators key slots by name, so a name the graph does not
/// declare reads as an empty slot rather than as an error.
/// </summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Observes that a montage holds a slot.")]
public sealed class ObserveMontageSlotTask : BehaviorTask<ObserveMontageSlotTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.observe-montage-slot";

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        ObserveMontageSlotTaskConfig config = Configuration;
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
