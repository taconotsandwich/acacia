namespace Acacia.Engine;

public enum AudioLfoWaveform : byte { Sine, Triangle, Saw, Square }

/// <summary>A gain multiplier evaluated once per output sample. Voice and bus pause freeze its phase; seeking does not reset it.</summary>
public abstract record AudioVolumeModulator
{
    private protected AudioVolumeModulator() { }

    internal FfiAudioVolumeModulator ToNative()
    {
        switch (this)
        {
            case AudioLfoModulator lfo:
                if (!Enum.IsDefined(lfo.Waveform)) throw new ArgumentOutOfRangeException(nameof(lfo.Waveform));
                Range(lfo.FrequencyHz, 0, 1000, nameof(lfo.FrequencyHz));
                if (lfo.FrequencyHz == 0) throw new ArgumentOutOfRangeException(nameof(lfo.FrequencyHz));
                Range(lfo.Phase, 0, 1, nameof(lfo.Phase));
                if (lfo.Phase == 1) throw new ArgumentOutOfRangeException(nameof(lfo.Phase));
                Bounds(lfo.Min, lfo.Max);
                return new FfiAudioVolumeModulator { Kind = 1, Waveform = (byte)lfo.Waveform,
                    RateHz = lfo.FrequencyHz, Phase = lfo.Phase, Min = lfo.Min, Max = lfo.Max };
            case AudioAhdsrModulator envelope:
                Range(envelope.Attack, 0, 86400, nameof(envelope.Attack));
                Range(envelope.Hold, 0, 86400, nameof(envelope.Hold));
                Range(envelope.Decay, 0, 86400, nameof(envelope.Decay));
                Range(envelope.Release, 0, 86400, nameof(envelope.Release));
                Range(envelope.Sustain, 0, 1, nameof(envelope.Sustain));
                return new FfiAudioVolumeModulator { Kind = 2, Attack = envelope.Attack,
                    Hold = envelope.Hold, Decay = envelope.Decay, Sustain = envelope.Sustain, Release = envelope.Release };
            case AudioRandomModulator random:
                Range(random.RateHz, 0, 1000, nameof(random.RateHz));
                Bounds(random.Min, random.Max);
                return new FfiAudioVolumeModulator { Kind = 3, Min = random.Min, Max = random.Max,
                    RateHz = random.RateHz, Seed = random.Seed };
            default:
                throw new InvalidOperationException("Unknown audio volume modulator.");
        }
    }

    internal static AudioVolumeModulator? FromNative(FfiAudioVolumeModulator value)
    {
        AudioVolumeModulator? result = value.Kind switch {
            0 => null,
            1 => new AudioLfoModulator((AudioLfoWaveform)value.Waveform, value.RateHz, value.Min, value.Max, value.Phase),
            2 => new AudioAhdsrModulator(value.Attack, value.Hold, value.Decay, value.Sustain, value.Release),
            3 => new AudioRandomModulator(value.Min, value.Max, value.RateHz, value.Seed),
            _ => throw new InvalidOperationException("Invalid native audio volume modulator."),
        };
        _ = result?.ToNative();
        return result;
    }

    private static void Bounds(float min, float max)
    {
        Range(min, 0, 16, nameof(min));
        Range(max, min, 16, nameof(max));
    }

    private static void Range(float value, float min, float max, string name)
    {
        if (!float.IsFinite(value) || value < min || value > max)
            throw new ArgumentOutOfRangeException(name, value, $"Expected a finite value in {min}..{max}.");
    }

    internal static void ValidateSlot(int slot)
    {
        if (slot is < 0 or >= 8) throw new ArgumentOutOfRangeException(nameof(slot));
    }
}

/// <summary>A periodic gain between Min and Max (0..16). Phase is in cycles [0,1); frequency is (0,1000] Hz.</summary>
public sealed record AudioLfoModulator(AudioLfoWaveform Waveform, float FrequencyHz, float Min = 0, float Max = 1, float Phase = 0) : AudioVolumeModulator;

/// <summary>Linear envelope with times in seconds and Sustain in [0,1]. KeyOff begins release from the current level; completion holds zero gain without stopping the voice.</summary>
public sealed record AudioAhdsrModulator(float Attack, float Hold, float Decay, float Sustain, float Release) : AudioVolumeModulator;

/// <summary>Seeded sample-and-hold gain between Min and Max (0..16). RateHz zero selects one value for the slot's lifetime.</summary>
public sealed record AudioRandomModulator(float Min, float Max, float RateHz = 0, ulong Seed = 0) : AudioVolumeModulator;
