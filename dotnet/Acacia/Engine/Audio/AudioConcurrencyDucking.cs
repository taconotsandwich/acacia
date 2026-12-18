namespace Acacia.Engine.Audio;

public readonly record struct AudioConcurrencyDucking
{
    public float VolumeScale { get; init; } = 1;
    public AudioDuckingMode Mode { get; init; }
    public float AttackSeconds { get; init; }
    public float RecoverySeconds { get; init; }
    public bool CanRecover { get; init; } = true;

    public AudioConcurrencyDucking() { }

    internal void Validate()
    {
        AudioGuards.RequireNonNegative(VolumeScale, nameof(VolumeScale));
        if (VolumeScale > 1)
            throw new ArgumentOutOfRangeException(nameof(VolumeScale));
        if (!EnumGuards.IsDefined(Mode))
            throw new ArgumentOutOfRangeException(nameof(Mode));
        AudioGuards.RequireNonNegative(AttackSeconds, nameof(AttackSeconds));
        AudioGuards.RequireNonNegative(RecoverySeconds, nameof(RecoverySeconds));
    }
}
