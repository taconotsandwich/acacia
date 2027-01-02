namespace Acacia.Engine.Audio;

public readonly record struct AudioConcurrencyDucking
{
    private readonly float? _volumeScale;
    private readonly bool _notCanRecover;

    public float VolumeScale
    {
        get => _volumeScale ?? 1;
        init => _volumeScale = Unset.Store(value, 1);
    }
    public AudioDuckingMode Mode { get; init; }
    public float AttackSeconds { get; init; }
    public float RecoverySeconds { get; init; }
    public bool CanRecover
    {
        get => !_notCanRecover;
        init => _notCanRecover = !value;
    }

    internal void Validate()
    {
        AudioGuards.RequireParameter(
            VolumeScale is >= 0 and <= 1
                && float.IsFinite(AttackSeconds)
                && AttackSeconds >= 0
                && float.IsFinite(RecoverySeconds)
                && RecoverySeconds >= 0,
            "concurrency",
            "ducking needs gain in 0..1 and finite non-negative fade times"
        );
        if (!EnumGuards.IsDefined(Mode))
            throw new ArgumentOutOfRangeException(nameof(Mode));
    }
}
