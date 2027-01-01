namespace Acacia.Engine.Audio;

public readonly record struct AudioEventPlayOptions
{
    public AudioListenerSelection? Listeners { get; init; }
    public float? Volume { get; init; }
    public float? PlaybackRate { get; init; }
    public AudioTimeStretchOptions? TimeStretch { get; init; }
    public AudioOwnerId? ConcurrencyOwner { get; init; }
    public Quantization Quantize { get; init; }
    public AudioPlacement? Placement { get; init; }

    internal void Validate()
    {
        Listeners?.Validate();
        if (Volume is { } volume)
            AudioEventInstance.RequireVolume(volume);
        if (PlaybackRate is { } playbackRate)
            AudioEventInstance.RequirePlaybackRate(playbackRate);
        TimeStretch?.Validate();
        if (Placement is { } placement)
            AudioEventInstance.RequirePlacement(placement, nameof(Placement));
        AudioClock.Validate(Quantize);
    }
}
