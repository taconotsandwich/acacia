namespace Acacia.Engine.Audio;

public readonly record struct MidiArticulation
{
    private readonly bool _notKeyTracking;
    private readonly float? _lfoHz;
    private readonly float? _lfoDelaySeconds;

    public MidiEnvelope Amplitude { get; init; }
    public MidiEnvelope Pitch { get; init; }
    public float PitchEnvelopeCents { get; init; }
    public bool KeyTracking
    {
        get => !_notKeyTracking;
        init => _notKeyTracking = !value;
    }
    public float Pan { get; init; }
    public float LfoHz
    {
        get => _lfoHz ?? 5;
        init => _lfoHz = AudioUnset.Store(value, 5);
    }
    public float LfoDelaySeconds
    {
        get => _lfoDelaySeconds ?? 0.01f;
        init => _lfoDelaySeconds = AudioUnset.Store(value, 0.01f);
    }
    public float LfoPitchCents { get; init; }
    public float LfoGainDb { get; init; }
    public float ModWheelPitchCents { get; init; }
    public float ModWheelGainDb { get; init; }

    internal FfiMidiArticulation ToNative() =>
        new()
        {
            Amplitude = Amplitude.ToNative(),
            Pitch = Pitch.ToNative(),
            PitchEnvelopeCents = PitchEnvelopeCents,
            KeyTracking = KeyTracking ? (byte)1 : (byte)0,
            Pan = Pan,
            LfoHz = LfoHz,
            LfoDelaySeconds = LfoDelaySeconds,
            LfoPitchCents = LfoPitchCents,
            LfoGainDb = LfoGainDb,
            ModWheelPitchCents = ModWheelPitchCents,
            ModWheelGainDb = ModWheelGainDb,
        };

    internal static MidiArticulation FromNative(FfiMidiArticulation value) =>
        new()
        {
            Amplitude = MidiEnvelope.FromNative(value.Amplitude),
            Pitch = MidiEnvelope.FromNative(value.Pitch),
            PitchEnvelopeCents = value.PitchEnvelopeCents,
            KeyTracking = value.KeyTracking != 0,
            Pan = value.Pan,
            LfoHz = value.LfoHz,
            LfoDelaySeconds = value.LfoDelaySeconds,
            LfoPitchCents = value.LfoPitchCents,
            LfoGainDb = value.LfoGainDb,
            ModWheelPitchCents = value.ModWheelPitchCents,
            ModWheelGainDb = value.ModWheelGainDb,
        };

    public unsafe void Validate()
    {
        var value = ToNative();
        AudioInterop.Check(
            NativeMethods.acacia_audio_midi_articulation_validate((IntPtr)(&value)),
            "MIDI articulation validation failed"
        );
    }
}
