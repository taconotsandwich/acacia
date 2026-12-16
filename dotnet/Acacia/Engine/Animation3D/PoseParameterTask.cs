#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>
/// A task writing one parameter. The animator keys parameters by declared name and compiled graphs
/// keep no parameter ids, so the name is the parameter's identity. The check against the graph happens
/// here because writes under deferred commands queue without validation.
/// </summary>
public abstract class PoseParameterTask<TConfig> : BehaviorTask<TConfig>
    where TConfig : struct, IPoseParameterConfig
{
    private Animator3D? _animator;
    private bool _checked;
    private PlaybackOwner _override;

    private protected abstract string TaskId { get; }

    private protected abstract AnimationParameterKind Kind { get; }

    /// <summary>Find the animator and check the parameter, once per activation.</summary>
    /// <returns>Null when ready to write, otherwise the status to return.</returns>
    private protected LayerStatus? Prepare(BehaviorTaskContext context, out Animator3D animator)
    {
        animator = _animator!;
        if (_checked)
            return null;

        TConfig config = Configuration;
        if (!PoseTasks.TryResolve(context, config.Target, TaskId, out animator))
            return LayerStatus.Failure;
        _animator = animator;

        switch (animator.FindParameter(config.Parameter, out AnimationParameterKind kind))
        {
            case PoseParameterLookup.GraphPending:
                return LayerStatus.Running;
            case PoseParameterLookup.Unknown:
                return AnimationTasks.Fail(
                    context,
                    TaskId,
                    AnimationTaskFailureKind.UnknownParameter,
                    $"The graph declares no parameter '{config.Parameter}'."
                );
        }

        if (kind != Kind)
            return AnimationTasks.Fail(
                context,
                TaskId,
                AnimationTaskFailureKind.IncompatibleParameter,
                $"Parameter '{config.Parameter}' is a {kind}, not a {Kind}."
            );

        _checked = true;
        return null;
    }

    private protected PlaybackOwner OverrideOwner()
    {
        if (_override == PlaybackOwner.None)
            _override = AnimationTasks.NewOwner();
        return _override;
    }

    protected override void Exit(BehaviorTaskContext context, ExitCause cause)
    {
        if (_override != PlaybackOwner.None)
            _animator!.ReleaseOwner(_override);
    }
}
