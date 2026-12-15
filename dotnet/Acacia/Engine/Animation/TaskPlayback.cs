#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Animation;

/// <summary>A playback a task started, in terms common to sprites and poses.</summary>
internal abstract class TaskPlayback
{
    /// <summary>Gets what reading <see cref="PlaybackResult.TargetLost"/> means for this playback.</summary>
    internal virtual AnimationTaskFailureKind LostKind => AnimationTaskFailureKind.PlaybackEnded;

    internal abstract PlaybackResult Result { get; }

    internal abstract void Stop(PlaybackStop stop);

    /// <summary>Stop it the way its owner's exit does, and reclaim its result.</summary>
    internal abstract void Release();
}

/// <summary>
/// The one playback a key holds. Its result is kept apart from the playback, since releasing a
/// playback reclaims the animator's copy and a stop under deferred commands applies later.
/// </summary>
internal sealed class KeyedPlayback
{
    private PlaybackResult _last = PlaybackResult.Unknown;

    internal TaskPlayback? Current { get; private set; }

    internal bool HeldByTask { get; set; }

    internal void Hold(TaskPlayback playback)
    {
        Current = playback;
        _last = PlaybackResult.Active;
    }

    internal PlaybackResult Read()
    {
        if (Current != null && _last == PlaybackResult.Active)
            _last = Current.Result;
        return _last;
    }

    internal void StopCurrent(PlaybackStop stop)
    {
        if (Read() != PlaybackResult.Active)
            return;
        Current!.Stop(stop);
        _last = PlaybackResult.Cancelled;
    }

    internal void ReleaseCurrent()
    {
        TaskPlayback? current = Current;
        Current = null;
        HeldByTask = false;
        current?.Release();
    }
}

/// <summary>The part of a playing task that is the same for every kind of playback.</summary>
internal sealed class TaskPlaybackRun
{
    private readonly string _task;
    private readonly AnimationTaskCompletion _completion;
    private readonly bool _named;
    private readonly KeyedPlayback _keyed;
    private bool _holds;

    internal TaskPlaybackRun(
        BehaviorTaskContext context,
        string task,
        PlaybackKey key,
        AnimationTaskCompletion completion)
    {
        _task = task;
        _completion = completion;
        _named = !key.IsNone;
        _keyed = _named ? context.Blackboard.Tasks().Keyed(key) : new KeyedPlayback();
    }

    /// <summary>
    /// Clear the key for a new playback and choose its owner. Replacing a playback from outside
    /// the key is the animator's replacement policy; one key holds one playback.
    /// </summary>
    internal bool TryClaim(BehaviorTaskContext context, out PlaybackOwner owner)
    {
        owner = PlaybackOwner.None;
        if (_keyed.HeldByTask)
        {
            AnimationTasks.Fail(
                context,
                _task,
                AnimationTaskFailureKind.PlaybackHeldByTask,
                "A running task holds this key's playback.");
            return false;
        }

        _keyed.ReleaseCurrent();
        if (_named || _completion == AnimationTaskCompletion.WhenFinished)
            owner = AnimationTasks.NewOwner();
        return true;
    }

    internal LayerStatus Begin(BehaviorTaskContext context, TaskPlayback playback)
    {
        _keyed.Hold(playback);
        if (_completion == AnimationTaskCompletion.WhenFinished)
        {
            _keyed.HeldByTask = true;
            _holds = true;
            return Tick(context);
        }

        PlaybackResult result = _keyed.Read();
        if (result == PlaybackResult.Rejected)
        {
            _keyed.ReleaseCurrent();
            return AnimationTasks.Fail(context, _task, AnimationTaskFailureKind.PlaybackEnded, "The animator rejected the playback.");
        }

        // With no key to read it from, nothing will ever claim this result.
        if (!_named)
            _keyed.ReleaseCurrent();
        return LayerStatus.Success;
    }

    internal LayerStatus Tick(BehaviorTaskContext context)
    {
        PlaybackResult result = _keyed.Read();
        return result switch
        {
            PlaybackResult.Active => LayerStatus.Running,
            PlaybackResult.Completed => LayerStatus.Success,
            _ => AnimationTasks.Fail(
                context,
                _task,
                result == PlaybackResult.TargetLost && _keyed.Current != null
                    ? _keyed.Current.LostKind
                    : AnimationTaskFailureKind.PlaybackEnded,
                $"The playback ended with {result}."),
        };
    }

    /// <summary>The task is ending. A playback it held stops, and its owner is released.</summary>
    internal void Exit(PlaybackStop stop)
    {
        if (!_holds)
            return;
        _holds = false;
        _keyed.StopCurrent(stop);
        _keyed.ReleaseCurrent();
    }
}
