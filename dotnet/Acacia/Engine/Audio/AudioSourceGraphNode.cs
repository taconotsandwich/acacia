using Acacia.Engine.Input;

namespace Acacia.Engine.Audio;

/// <summary>Typed construction settings; connections use the native validator's named pins.</summary>
internal sealed class AudioSourceGraphNode
{
    internal IReadOnlyDictionary<string, object> Value { get; }

    private AudioSourceGraphNode(Dictionary<string, object> value) => Value = value;

    internal static Dictionary<string, object> Table(params (string Key, object Value)[] entries) =>
        entries.ToDictionary(entry => entry.Key, entry => entry.Value, StringComparer.Ordinal);

    public static AudioSourceGraphNode Input(string name, AudioGraphSignal signal, AudioGraphValue? initial = null)
    {
        var value = Table(("type", "input"), ("name", name), ("signal", signal.ToValue()));
        if (initial is { } state)
            value.Add("default", state.ToValue());
        return new(value);
    }

    public static AudioSourceGraphNode Constant(AudioGraphValue value) =>
        new(Table(("type", "constant"), ("value", value.ToValue())));

    public static AudioSourceGraphNode Oscillator(AudioOscillatorOptions? options = null)
    {
        var o = options ?? new AudioOscillatorOptions();
        AudioGuards.RequireGraph(
            double.IsFinite(o.Frequency) && o.Frequency > 0,
            "frequency must be finite and positive"
        );
        _ = o.ToNative();
        return new(
            Table(
                ("type", "oscillator"),
                (
                    "options",
                    Table(
                        ("waveform", o.Waveform.ToString().ToLowerInvariant()),
                        ("frequency", o.Frequency),
                        ("noise_seed", o.NoiseSeed)
                    )
                )
            )
        );
    }

    public static AudioSourceGraphNode Wind(AudioWindOptions? options = null)
    {
        var o = options ?? new AudioWindOptions();
        return new(
            Table(
                ("type", "wind"),
                (
                    "options",
                    Table(
                        ("seed", o.Seed),
                        ("speed", o.Speed),
                        ("intensity", o.Intensity),
                        ("low_hz", o.LowHz),
                        ("high_hz", o.HighHz),
                        ("q", o.Q),
                        ("turbulence", o.Turbulence)
                    )
                )
            )
        );
    }

    public static AudioSourceGraphNode Modal(AudioModalOptions? options = null)
    {
        var o = options ?? new AudioModalOptions();
        EnumGuards.ThrowIfUndefined(o.Material, nameof(o.Material));
        var value = Table(("material", o.Material.ToString().ToLowerInvariant()), ("fundamental_hz", o.FundamentalHz));
        if (o.Modes is { Count: > 0 } modes)
            value.Add(
                "modes",
                modes
                    .Select(mode =>
                        (object)Table(("frequency", mode.Frequency), ("decay", mode.Decay), ("gain", mode.Gain))
                    )
                    .ToArray()
            );
        return new(Table(("type", "modal"), ("options", value)));
    }

    public static AudioSourceGraphNode Clip(string clip, ushort channels, bool looping = false, bool autoplay = true) =>
        new(
            Table(
                ("type", "clip"),
                ("clip", clip),
                ("channels", channels),
                ("looping", looping),
                ("autoplay", autoplay)
            )
        );

    public static AudioSourceGraphNode Granular(string clip, AudioGranularOptions? options = null, bool autoplay = true)
    {
        var o = options ?? new AudioGranularOptions();
        InGraph(() => o.ToNative());
        return new(
            Table(
                ("type", "granular"),
                ("clip", clip),
                ("autoplay", autoplay),
                (
                    "options",
                    Table(
                        ("max_grains", o.MaxGrains),
                        ("grains_per_second", o.GrainsPerSecond),
                        ("grain_seconds", o.GrainSeconds),
                        ("duration_spread", o.DurationSpread),
                        ("position_spread_seconds", o.PositionSpreadSeconds),
                        ("grain_pitch", o.GrainPitch),
                        ("pitch_spread_semitones", o.PitchSpreadSemitones),
                        ("pan", o.Pan),
                        ("pan_spread", o.PanSpread),
                        ("volume", o.Volume),
                        ("volume_spread", o.VolumeSpread),
                        ("probability", o.Probability),
                        ("playback_rate", o.PlaybackRate),
                        ("looping", o.Looping),
                        ("envelope", o.Envelope.ToString().ToLowerInvariant()),
                        ("seed", o.Seed)
                    )
                )
            )
        );
    }

    public static AudioSourceGraphNode Effect(AudioEffectPreset preset, ushort channels)
    {
        AudioGuards.RequireGraph(!preset.Sidechain.HasValue, "bus detector input requires a voice or bus effect chain");
        InGraph(() => preset.Validate());
        var effect =
            preset.Kind == AudioEffectKind.Custom
                ? Table(("processor", preset.Processor!))
                : Table(("type", preset.Kind.ToString()));
        if (preset.ImpulseResponse is { Length: > 0 } impulse)
        {
            if (preset.Kind != AudioEffectKind.ConvolutionReverb)
                throw new ArgumentException("Only convolution uses an impulse response.", nameof(preset));
            effect.Add("ir", impulse);
        }
        var parameters = (preset.Parameters ?? Array.Empty<AudioEffectParameter>())
            .Select(parameter => (object)new object[] { parameter.Index, PresetValue(parameter.Value) })
            .ToArray();
        return new(
            Table(
                ("type", "effect"),
                ("channels", channels),
                ("effect", Table(("effect", effect), ("parameters", parameters), ("bypass", preset.Bypass)))
            )
        );
    }

    /// <summary>
    /// Runs a check Rust makes on a node's settings while it validates the graph: Rust refuses the graph, in the
    /// words of the settings' refusal.
    /// </summary>
    private static void InGraph(Action check)
    {
        try
        {
            check();
        }
        catch (AudioException refusal)
        {
            throw AudioException.InvalidGraph(refusal.Message);
        }
    }

    private static object PresetValue(AudioEffectParameterValue value) =>
        value switch
        {
            AudioEffectParameterValue.Float v => Table(("Float", v.Value)),
            AudioEffectParameterValue.Integer v => Table(("Integer", v.Value)),
            AudioEffectParameterValue.Boolean v => Table(("Boolean", v.Value)),
            AudioEffectParameterValue.Data v => Table(("Data", v.Value.ToArray().Select(b => (object)b).ToArray())),
            _ => throw new ArgumentException("Unknown audio effect parameter value type.", nameof(value)),
        };

    public static AudioSourceGraphNode Gain(ushort channels, float gain = 1) =>
        new(Table(("type", "gain"), ("channels", channels), ("gain", gain)));

    public static AudioSourceGraphNode Mix(ushort channels, ushort inputs) =>
        new(Table(("type", "mix"), ("channels", channels), ("inputs", inputs)));

    public static AudioSourceGraphNode Math(AudioGraphMath operation)
    {
        EnumGuards.ThrowIfUndefined(operation, nameof(operation));
        return new(Table(("type", "math"), ("operation", operation.ToString().ToLowerInvariant())));
    }

    public static AudioSourceGraphNode Greater() => new(Table(("type", "greater")));

    public static AudioSourceGraphNode Select(AudioGraphSignal signal) =>
        new(Table(("type", "select"), ("signal", signal.ToValue())));

    public static AudioSourceGraphNode Delay(AudioGraphSignal signal, uint frames) =>
        new(Table(("type", "delay"), ("signal", signal.ToValue()), ("frames", frames)));

    public static AudioSourceGraphNode OnStart() => new(Table(("type", "on_start")));

    public static AudioSourceGraphNode Interval(float seconds) =>
        new(Table(("type", "interval"), ("seconds", seconds)));

    public static AudioSourceGraphNode TriggerMerge(ushort inputs) =>
        new(Table(("type", "trigger_merge"), ("inputs", inputs)));

    public static AudioSourceGraphNode TriggerGate() => new(Table(("type", "trigger_gate")));

    public static AudioSourceGraphNode SampleHold(AudioGraphValue initial) =>
        new(Table(("type", "sample_hold"), ("initial", initial.ToValue())));
}
