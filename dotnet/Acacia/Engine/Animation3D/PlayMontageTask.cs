#nullable enable

using Acacia.Engine.Animation;
using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation3D;

/// <summary>Plays a montage on an <see cref="Animator3D"/>, in the slot the montage names.</summary>
[BehaviorTaskType(Id, Category = "Animation", Tooltip = "Plays a montage on an Animator3D.")]
public sealed class PlayMontageTask : BehaviorTask<PlayMontageTaskConfig>
{
    /// <summary>The task's stable identifier.</summary>
    public const string Id = "acacia.animation3d.play-montage";

    private AssetHandle<MontageAsset>? _asset;
    private TaskPlaybackRun? _run;

    protected override LayerStatus Tick(BehaviorTaskContext context)
    {
        if (_run != null)
            return _run.Tick(context);

        _asset ??= Assets.Load(Configuration.Montage);
        if (_asset.HasFailed)
            return AnimationTasks.Fail(
                context,
                Id,
                AnimationTaskFailureKind.MissingAsset,
                $"Montage '{Configuration.Montage}' did not load."
            );
        return _asset.IsLoaded ? Start(context, _asset) : LayerStatus.Running;
    }

    protected override void Exit(BehaviorTaskContext context, ExitCause cause)
    {
        _run?.Exit(Configuration.OnExit);
        // The animator keeps what it plays; this only gives up the task's own reference.
        _asset?.Dispose();
    }

    private LayerStatus Start(BehaviorTaskContext context, AssetHandle<MontageAsset> asset)
    {
        PlayMontageTaskConfig config = Configuration;
        if (!PoseTasks.TryResolve(context, config.Target, Id, out Animator3D animator))
            return LayerStatus.Failure;
        var run = new TaskPlaybackRun(context, Id, config.Playback, config.Completion);
        if (!run.TryClaim(context, out PlaybackOwner owner))
            return LayerStatus.Failure;
        try
        {
            AnimationPlayback playback = animator.PlayMontage(
                asset,
                config.Replacement,
                config.Speed,
                owner,
                config.OnExit
            );
            _run = run;
            return run.Begin(context, new PoseTaskPlayback(animator, playback, owner));
        }
        catch (Exception exception) when (AnimationTasks.IsRefusal(exception))
        {
            return AnimationTasks.Refused(context, Id, exception);
        }
    }
}
