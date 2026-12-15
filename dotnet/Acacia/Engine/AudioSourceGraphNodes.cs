namespace Acacia.Engine;

public enum AudioGraphSignalKind { Float, Integer, Boolean, Trigger, Audio }
public enum AudioGraphMath { Add, Subtract, Multiply, Divide, Minimum, Maximum }

public readonly record struct AudioGraphSignal(AudioGraphSignalKind Kind, ushort Channels = 0)
{
    public static AudioGraphSignal Float => new(AudioGraphSignalKind.Float);
    public static AudioGraphSignal Integer => new(AudioGraphSignalKind.Integer);
    public static AudioGraphSignal Boolean => new(AudioGraphSignalKind.Boolean);
    public static AudioGraphSignal Trigger => new(AudioGraphSignalKind.Trigger);
    public static AudioGraphSignal Audio(ushort channels) => new(AudioGraphSignalKind.Audio, channels);

    internal Dictionary<string, object> ToValue()
    {
        EnumGuards.ThrowIfUndefined(Kind, nameof(Kind));
        var value = AudioSourceGraphNode.Table(("type", Kind.ToString().ToLowerInvariant()));
        if (Kind == AudioGraphSignalKind.Audio) value.Add("channels", Channels);
        else if (Channels != 0) throw new ArgumentException("Only audio signals have channels.");
        return value;
    }
}

public readonly record struct AudioGraphValue
{
    public AudioGraphSignalKind Kind { get; }
    public float Float { get; }
    public int Integer { get; }
    public bool Boolean { get; }

    public AudioGraphValue(float value) { Kind = AudioGraphSignalKind.Float; Float = value; }
    public AudioGraphValue(int value) { Kind = AudioGraphSignalKind.Integer; Integer = value; }
    public AudioGraphValue(bool value) { Kind = AudioGraphSignalKind.Boolean; Boolean = value; }

    internal Dictionary<string, object> ToValue() => AudioSourceGraphNode.Table(
        ("type", Kind.ToString().ToLowerInvariant()),
        ("value", Kind switch {
            AudioGraphSignalKind.Float => (object)Float,
            AudioGraphSignalKind.Integer => Integer,
            AudioGraphSignalKind.Boolean => Boolean,
            _ => throw new InvalidOperationException("Invalid graph value type."),
        }));
}

public enum AudioModalMaterial { Metal, Wood, Glass, Stone }

/// <summary>One decaying sine: frequency in Hz, seconds to fall 60 dB, and the amplitude a full strike gives it.</summary>
public readonly record struct AudioModalMode(float Frequency, float Decay, float Gain);

public readonly record struct AudioModalOptions
{
    public AudioModalOptions() { }
    public AudioModalMaterial Material { get; init; } = AudioModalMaterial.Metal;
    public float FundamentalHz { get; init; } = 440f;
    /// <summary>Replaces the material's preset when not empty; frequencies are then in Hz.</summary>
    public IReadOnlyList<AudioModalMode>? Modes { get; init; }
}

public readonly record struct AudioWindOptions
{
    public AudioWindOptions() { }
    public uint Seed { get; init; } = 0x9E37_79B9;
    public float Speed { get; init; } = 0.5f;
    public float Intensity { get; init; } = 1f;
    public float LowHz { get; init; } = 200f;
    public float HighHz { get; init; } = 4000f;
    public float Q { get; init; } = 1f;
    public float Turbulence { get; init; } = 0.3f;
}

public readonly record struct AudioGraphPin(uint Node, string Pin)
{
    internal Dictionary<string, object> ToValue() => AudioSourceGraphNode.Table(("node", Node), ("pin", Pin));
}

/// <summary>Typed construction settings; connections use the native validator's named pins.</summary>
public sealed class AudioSourceGraphNode
{
    internal IReadOnlyDictionary<string, object> Value { get; }
    private AudioSourceGraphNode(Dictionary<string, object> value) => Value = value;

    internal static Dictionary<string, object> Table(params (string Key, object Value)[] entries) =>
        entries.ToDictionary(entry => entry.Key, entry => entry.Value, StringComparer.Ordinal);

    public static AudioSourceGraphNode Input(string name, AudioGraphSignal signal, AudioGraphValue? initial = null)
    {
        var value = Table(("type", "input"), ("name", name), ("signal", signal.ToValue()));
        if (initial is { } state) value.Add("default", state.ToValue());
        return new(value);
    }

    public static AudioSourceGraphNode Constant(AudioGraphValue value) => new(Table(("type", "constant"), ("value", value.ToValue())));
    public static AudioSourceGraphNode Oscillator(AudioOscillatorOptions? options = null)
    {
        var o = options ?? new AudioOscillatorOptions();
        _ = o.ToNative();
        return new(Table(("type", "oscillator"), ("options", Table(
            ("waveform", o.Waveform.ToString().ToLowerInvariant()), ("frequency", o.Frequency), ("noise_seed", o.NoiseSeed)))));
    }

    public static AudioSourceGraphNode Wind(AudioWindOptions? options = null)
    {
        var o = options ?? new AudioWindOptions();
        return new(Table(("type", "wind"), ("options", Table(
            ("seed", o.Seed), ("speed", o.Speed), ("intensity", o.Intensity), ("low_hz", o.LowHz),
            ("high_hz", o.HighHz), ("q", o.Q), ("turbulence", o.Turbulence)))));
    }

    public static AudioSourceGraphNode Modal(AudioModalOptions? options = null)
    {
        var o = options ?? new AudioModalOptions();
        EnumGuards.ThrowIfUndefined(o.Material, nameof(o.Material));
        var value = Table(("material", o.Material.ToString().ToLowerInvariant()), ("fundamental_hz", o.FundamentalHz));
        if (o.Modes is { Count: > 0 } modes)
            value.Add("modes", modes.Select(mode => (object)Table(
                ("frequency", mode.Frequency), ("decay", mode.Decay), ("gain", mode.Gain))).ToArray());
        return new(Table(("type", "modal"), ("options", value)));
    }

    public static AudioSourceGraphNode Clip(string clip, ushort channels, bool looping = false, bool autoplay = true) =>
        new(Table(("type", "clip"), ("clip", clip), ("channels", channels), ("looping", looping), ("autoplay", autoplay)));

    public static AudioSourceGraphNode Granular(string clip, AudioGranularOptions? options = null, bool autoplay = true)
    {
        var o = options ?? new AudioGranularOptions();
        _ = o.ToNative();
        return new(Table(("type", "granular"), ("clip", clip), ("autoplay", autoplay), ("options", Table(
            ("max_grains", o.MaxGrains), ("grains_per_second", o.GrainsPerSecond), ("grain_seconds", o.GrainSeconds),
            ("duration_spread", o.DurationSpread), ("position_spread_seconds", o.PositionSpreadSeconds),
            ("grain_pitch", o.GrainPitch), ("pitch_spread_semitones", o.PitchSpreadSemitones),
            ("pan", o.Pan), ("pan_spread", o.PanSpread), ("volume", o.Volume), ("volume_spread", o.VolumeSpread),
            ("probability", o.Probability), ("playback_rate", o.PlaybackRate), ("looping", o.Looping),
            ("envelope", o.Envelope.ToString().ToLowerInvariant()), ("seed", o.Seed)))));
    }

    public static AudioSourceGraphNode Effect(AudioEffectPreset preset, ushort channels)
    {
        preset.Validate();
        if (preset.Sidechain.HasValue)
            throw new ArgumentException("Bus detector input requires a voice or bus effect chain.", nameof(preset));
        var effect = preset.Kind == AudioEffectKind.Custom
            ? Table(("processor", preset.Processor!))
            : Table(("type", preset.Kind.ToString()));
        if (preset.ImpulseResponse is { Length: > 0 } impulse)
        {
            if (preset.Kind != AudioEffectKind.ConvolutionReverb) throw new ArgumentException("Only convolution uses an impulse response.", nameof(preset));
            effect.Add("ir", impulse);
        }
        var parameters = (preset.Parameters ?? Array.Empty<AudioEffectParameter>())
            .Select(parameter => (object)new object[] { parameter.Index, PresetValue(parameter.Value) }).ToArray();
        return new(Table(("type", "effect"), ("channels", channels), ("effect", Table(
            ("effect", effect), ("parameters", parameters), ("bypass", preset.Bypass)))));
    }

    private static object PresetValue(AudioEffectParameterValue value) => value.Kind switch
    {
        AudioEffectParameterValueKind.Float => Table(("Float", value.FloatValue)),
        AudioEffectParameterValueKind.Integer => Table(("Integer", value.IntegerValue)),
        AudioEffectParameterValueKind.Boolean => Table(("Boolean", value.BooleanValue)),
        AudioEffectParameterValueKind.Data => Table(
            ("Data", value.DataValue.ToArray().Select(b => (object)b).ToArray())),
        _ => throw new ArgumentException("Unknown audio effect parameter value type.", nameof(value)),
    };

    public static AudioSourceGraphNode Gain(ushort channels, float gain = 1) => new(Table(("type", "gain"), ("channels", channels), ("gain", gain)));
    public static AudioSourceGraphNode Mix(ushort channels, ushort inputs) => new(Table(("type", "mix"), ("channels", channels), ("inputs", inputs)));
    public static AudioSourceGraphNode Math(AudioGraphMath operation)
    {
        EnumGuards.ThrowIfUndefined(operation, nameof(operation));
        return new(Table(("type", "math"), ("operation", operation.ToString().ToLowerInvariant())));
    }
    public static AudioSourceGraphNode Greater() => new(Table(("type", "greater")));
    public static AudioSourceGraphNode Select(AudioGraphSignal signal) => new(Table(("type", "select"), ("signal", signal.ToValue())));
    public static AudioSourceGraphNode Delay(AudioGraphSignal signal, uint frames) => new(Table(("type", "delay"), ("signal", signal.ToValue()), ("frames", frames)));
    public static AudioSourceGraphNode OnStart() => new(Table(("type", "on_start")));
    public static AudioSourceGraphNode Interval(float seconds) => new(Table(("type", "interval"), ("seconds", seconds)));
    public static AudioSourceGraphNode TriggerMerge(ushort inputs) => new(Table(("type", "trigger_merge"), ("inputs", inputs)));
    public static AudioSourceGraphNode TriggerGate() => new(Table(("type", "trigger_gate")));
    public static AudioSourceGraphNode SampleHold(AudioGraphValue initial) => new(Table(("type", "sample_hold"), ("initial", initial.ToValue())));
}
