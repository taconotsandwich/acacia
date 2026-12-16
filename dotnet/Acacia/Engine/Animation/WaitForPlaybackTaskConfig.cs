#nullable enable

namespace Acacia.Engine.Animation;

/// <param name="Playback">The key to wait on.</param>
/// <param name="Until">Which endings satisfy the wait.</param>
public readonly record struct WaitForPlaybackTaskConfig(
    PlaybackKey Playback,
    PlaybackWaitCondition Until = PlaybackWaitCondition.Completed
);
