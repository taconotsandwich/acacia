#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Fires a trigger parameter.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Fires a trigger parameter on an Animator3D.")]
public sealed class FirePoseTriggerTask : PoseParameterTask<FirePoseTriggerTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.fire-trigger";

    private protected override string TaskId => Id;

    private protected override AnimationParameterKind Kind => AnimationParameterKind.Trigger;

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        if (Prepare(context, out Animator3D animator) is { } status)
            return status;
        try
        {
            animator.SetTriggerByName(Configuration.Parameter);
            return LayerStatus.Success;
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}
