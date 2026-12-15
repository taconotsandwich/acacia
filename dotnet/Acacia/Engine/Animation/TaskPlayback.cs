#nullable enable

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
