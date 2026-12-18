namespace Acacia.Engine.Audio;

public readonly record struct AudioEventPlayOptions
{
    public AudioListenerSelection? Listeners { get; init; }
    public float? Volume { get; init; }
    public float? PlaybackRate { get; init; }
    public AudioTimeStretchOptions? TimeStretch { get; init; }
    public ulong ConcurrencyOwner { get; init; }
    public Quantization Quantize { get; init; }
    public AudioPlacement? Placement { get; init; }

    internal void Validate()
    {
        Listeners?.Validate();
        if (Volume is { } volume)
            AudioGuards.RequireNonNegative(volume, nameof(Volume));
        if (PlaybackRate is { } playbackRate)
            AudioGuards.RequirePositive(playbackRate, nameof(PlaybackRate));
        AudioClock.Validate(Quantize);
        TimeStretch?.Validate();
        if (Placement is { } placement)
            AudioGuards.RequirePlacement(placement, nameof(Placement));
    }
}
