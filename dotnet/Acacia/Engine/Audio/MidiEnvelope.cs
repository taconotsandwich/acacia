namespace Acacia.Engine.Audio;

public readonly record struct MidiEnvelope
{
    public MidiEnvelope() { }

    public float AttackSeconds { get; init; }
    public float DecaySeconds { get; init; }
    public float Sustain { get; init; } = 1;
    public float ReleaseSeconds { get; init; }
    public float VelocityAttackCents { get; init; }
    public float KeyDecayCents { get; init; }

    internal FfiMidiEnvelope ToNative() =>
        new()
        {
            AttackSeconds = AttackSeconds,
            DecaySeconds = DecaySeconds,
            Sustain = Sustain,
            ReleaseSeconds = ReleaseSeconds,
            VelocityAttackCents = VelocityAttackCents,
            KeyDecayCents = KeyDecayCents,
        };

    internal static MidiEnvelope FromNative(FfiMidiEnvelope value) =>
        new()
        {
            AttackSeconds = value.AttackSeconds,
            DecaySeconds = value.DecaySeconds,
            Sustain = value.Sustain,
            ReleaseSeconds = value.ReleaseSeconds,
            VelocityAttackCents = value.VelocityAttackCents,
            KeyDecayCents = value.KeyDecayCents,
        };
}
