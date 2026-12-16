#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>A task overriding one parameter with a blackboard value on every tick, until it ends.</summary>
public abstract class BindPoseParameterTask<TConfig, TValue> : PoseParameterTask<TConfig>
    where TConfig : struct, IPoseParameterConfig
{
    private protected abstract string BlackboardKey { get; }

    private protected abstract void Write(Animator3D animator, PlaybackOwner owner, TValue value);

    protected sealed override LayerStatus Tick(BehaviorTaskContext context)
    {
        if (Prepare(context, out Animator3D animator) is { } status)
            return status;
        if (!context.Blackboard.TryGet(BlackboardKey, out TValue value))
            return AnimationTasks.Fail(
                context,
                TaskId,
                AnimationTaskFailureKind.MissingBlackboardValue,
                $"The blackboard has no {typeof(TValue).Name} under '{BlackboardKey}'."
            );
        try
        {
            Write(animator, OverrideOwner(), value);
            return LayerStatus.Running;
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, TaskId, exception);
        }
    }
}
