#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>A task writing a configured value to one parameter.</summary>
public abstract class SetPoseParameterTask<TConfig> : PoseParameterTask<TConfig>
    where TConfig : struct, IPoseParameterConfig
{
    private bool _overriding;

    private protected abstract PoseParameterScope Scope { get; }

    private protected abstract void Write(Animator3D animator);

    private protected abstract void Write(Animator3D animator, PlaybackOwner owner);

    protected sealed override LayerStatus Tick(BehaviorTaskContext context)
    {
        if (_overriding)
            return LayerStatus.Running;
        if (Prepare(context, out Animator3D animator) is { } status)
            return status;
        try
        {
            if (Scope == PoseParameterScope.Persist)
            {
                Write(animator);
                return LayerStatus.Success;
            }

            Write(animator, OverrideOwner());
            _overriding = true;
            return LayerStatus.Running;
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, TaskId, exception);
        }
    }
}
