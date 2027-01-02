#nullable enable

namespace Acacia.Engine.Audio;

/// <summary>What a concurrency decision started, refused or replaced.</summary>
public abstract record AudioConcurrencyPlayback
{
    private AudioConcurrencyPlayback() { }

    /// <summary>An audio event instance.</summary>
    public sealed record Event(AudioEventId Id) : AudioConcurrencyPlayback;

    /// <summary>A single voice.</summary>
    public sealed record Voice(AudioVoiceId Id) : AudioConcurrencyPlayback;

    /// <summary>The playback a native notice names, or null for a kind that does not exist.</summary>
    internal static AudioConcurrencyPlayback? FromNative(byte kind, uint id) =>
        kind switch
        {
            0 => new Event(new AudioEventId(id)),
            1 => new Voice(new AudioVoiceId(id)),
            _ => null,
        };
}
