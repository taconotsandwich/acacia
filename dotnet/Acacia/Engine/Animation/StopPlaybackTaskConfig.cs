#nullable enable

namespace Acacia.Engine.Animation;

/// <param name="Playback">The key to stop.</param>
/// <param name="Stop">How the playback leaves. Sprites have nothing to fade and hold their frame.</param>
public readonly record struct StopPlaybackTaskConfig(PlaybackKey Playback, PlaybackStop Stop = PlaybackStop.BlendOut);
