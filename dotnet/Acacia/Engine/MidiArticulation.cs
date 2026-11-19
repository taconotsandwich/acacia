namespace Acacia.Engine;

public readonly record struct MidiEnvelope
{
    public MidiEnvelope() { }
    public float AttackSeconds { get; init; }
    public float DecaySeconds { get; init; }
    public float Sustain { get; init; } = 1;
    public float ReleaseSeconds { get; init; }
    public float VelocityAttackCents { get; init; }
    public float KeyDecayCents { get; init; }
    internal FfiMidiEnvelope ToNative() => new()
    {
        AttackSeconds = AttackSeconds, DecaySeconds = DecaySeconds, Sustain = Sustain,
        ReleaseSeconds = ReleaseSeconds, VelocityAttackCents = VelocityAttackCents, KeyDecayCents = KeyDecayCents,
    };
    internal static MidiEnvelope FromNative(FfiMidiEnvelope value) => new()
    {
        AttackSeconds = value.AttackSeconds, DecaySeconds = value.DecaySeconds, Sustain = value.Sustain,
        ReleaseSeconds = value.ReleaseSeconds, VelocityAttackCents = value.VelocityAttackCents, KeyDecayCents = value.KeyDecayCents,
    };
}

public readonly record struct MidiArticulation
{
    public MidiArticulation() { }
    public MidiEnvelope Amplitude { get; init; } = new();
    public MidiEnvelope Pitch { get; init; } = new();
    public float PitchEnvelopeCents { get; init; }
    public bool KeyTracking { get; init; } = true;
    public float Pan { get; init; }
    public float LfoHz { get; init; } = 5;
    public float LfoDelaySeconds { get; init; } = 0.01f;
    public float LfoPitchCents { get; init; }
    public float LfoGainDb { get; init; }
    public float ModWheelPitchCents { get; init; }
    public float ModWheelGainDb { get; init; }
    internal FfiMidiArticulation ToNative() => new()
    {
        Amplitude = Amplitude.ToNative(), Pitch = Pitch.ToNative(), PitchEnvelopeCents = PitchEnvelopeCents,
        KeyTracking = KeyTracking ? (byte)1 : (byte)0, Pan = Pan, LfoHz = LfoHz,
        LfoDelaySeconds = LfoDelaySeconds, LfoPitchCents = LfoPitchCents, LfoGainDb = LfoGainDb,
        ModWheelPitchCents = ModWheelPitchCents, ModWheelGainDb = ModWheelGainDb,
    };
    internal static MidiArticulation FromNative(FfiMidiArticulation value) => new()
    {
        Amplitude = MidiEnvelope.FromNative(value.Amplitude), Pitch = MidiEnvelope.FromNative(value.Pitch),
        PitchEnvelopeCents = value.PitchEnvelopeCents, KeyTracking = value.KeyTracking != 0,
        Pan = value.Pan, LfoHz = value.LfoHz, LfoDelaySeconds = value.LfoDelaySeconds,
        LfoPitchCents = value.LfoPitchCents, LfoGainDb = value.LfoGainDb,
        ModWheelPitchCents = value.ModWheelPitchCents, ModWheelGainDb = value.ModWheelGainDb,
    };
    public unsafe void Validate()
    {
        var value = ToNative();
        AudioInterop.Check(NativeMethods.acacia_audio_midi_articulation_validate((IntPtr)(&value)), "MIDI articulation validation failed");
    }
}
