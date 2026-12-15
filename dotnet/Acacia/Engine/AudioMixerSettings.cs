using System.ComponentModel;
using System.Text.Json;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>Project-wide audio mixer configuration including sample rate, buffer size, and voice limits.</summary>
[IgnoreUnknownKeys]
[ProjectSettings("audio_mixer")]
public class AudioMixerSettings : AcaciaDataAsset, ISerializationCallbacks
{
    /// <summary>Output sample rate in Hz.</summary>
    public int sample_rate = 48000;

    /// <summary>Audio buffer size in samples. Smaller values reduce latency but increase CPU load.</summary>
    public int buffer_size = 512;

    /// <summary>Maximum number of simultaneously audible voices sent to the audio device.</summary>
    public int physical_voices = 64;

    /// <summary>Maximum number of tracked voices, including those virtualized when exceeding physical voice count.</summary>
    public int virtual_voices = 512;

    public int command_queue_capacity = 4096;

    public int stream_ring_ms = 1500;

    public int stream_decode_frames = 1024;
    public int stream_read_chunk_bytes = 131072;
    public int stream_refill_percent = 50;
    public int stream_prebuffer_percent = 25;

    public int max_stream_voices = 16;

    /// <summary>The spatializer native code applies; managed code does not load it.</summary>
    [NonSerialized]
    public AudioSpatializer spatializer = AudioSpatializer.Panning;

    /// <summary>Speed of sound in meters per second for spatial calculations.</summary>
    public float speed_of_sound = 343.0f;

    public AudioSpeakerLayout? mix_layout;

    public string? output_device;

    public AudioBackend? output_backend;

    public AudioBackend? output_fallback_backend;

    public AudioOutputMode output_mode = AudioOutputMode.Realtime;

    public AudioMasterConfig master = new();
    public AudioBusConfig[] buses = [
        new() { name = "Music" }, new() { name = "SFX" },
        new() { name = "Voice" }, new() { name = "UI" },
    ];
    public AudioRetiredBusConfig[] retired_buses = [];
    public AudioSendConfig[] sends = [];
    public AudioVcaConfig[] vcas = [];

    /// <summary>A blank output device selects the default device, as it does natively.</summary>
    void ISerializationCallbacks.OnAfterLoad()
    {
        if (string.IsNullOrWhiteSpace(output_device))
            output_device = null;
    }
}

[Serializable]
public sealed class AudioMasterConfig
{
    public float volume_db;
    public AudioEffectPreset[] effects = [];
}

[Serializable]
public sealed class AudioBusConfig
{
    public string name = "";
    public uint? id;
    public string? parent;
    public float volume_db;
    public string? vca;
    public AudioEffectPreset[] effects = [];
    public AudioSidechainConfig? sidechain;
}

/// <summary>A bus id that must never be reused, so constants compiled against a removed bus cannot name another.</summary>
[Serializable]
public sealed class AudioRetiredBusConfig
{
    public uint id;
    public string? name;
    public string? replacement;
}

public enum AudioSendTap { PreFader, PostFader }

[Serializable]
public sealed class AudioSendConfig
{
    public string source = "";
    public string target = "";
    public float level;
    public AudioSendTap tap = AudioSendTap.PostFader;
}

[Serializable]
public sealed class AudioVcaConfig
{
    public string name = "";
    public float volume_db;
}

[Serializable]
public sealed class AudioSidechainConfig
{
    public string key_bus = "";
    public float threshold_db = -24f;
    public float ratio = 4f;
    public float attack_ms = 10f;
    public float release_ms = 100f;
}

/// <summary>
/// The tree encoding of the audio settings values that keep the native mixer's spelling: a
/// backend by its native id, and a speaker layout and an effect preset as the tables the
/// native configuration reads. The generated codecs call it for those types.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class AudioSettingsDataValues
{
    private static readonly string[] SpeakerNames = Names<AudioSpeaker>();
    private static readonly string[] Crossovers = ["low_crossover_hz", "high_crossover_hz"];
    private static readonly string[] BandNames = ["upper_threshold_db", "upper_ratio", "lower_threshold_db",
        "lower_ratio", "attack_ms", "release_ms", "gain_db"];
    /// <summary>The native keys put an underscore before each digit, which the naming policy does not.</summary>
    private static readonly string[] HarmonizerNames = ["voice_1_semitones", "voice_1_level", "voice_2_semitones",
        "voice_2_level", "mix"];
    private const int Bands = 3;
    private const string Lookahead = "lookahead_ms";
    private const string TopCrossover = "top_crossover_hz";
    private const string TopBand = "top_band";

    public static AudioBackend ReadBackend(object node)
    {
        if (node is string id)
        {
            foreach (AudioBackend backend in Enum.GetValues<AudioBackend>())
            {
                if (id == backend.Id())
                    return backend;
            }
        }
        return DataValueReader.ToEnum<AudioBackend>(node);
    }

    public static object WriteBackend(AudioBackend backend) => backend.Id();

    public static AudioSpeakerLayout? ReadSpeakerLayout(object node)
    {
        if (TreeReader.IsNull(node))
            return null;
        Dictionary<string, object> table = TreeReader.TableOf(node);
        table.TryGetValue("kind", out object? kind);
        try
        {
            return kind switch
            {
                "discrete" => table.TryGetValue("channels", out object? channels) && channels is long count
                    ? AudioSpeakerLayout.Discrete(checked((int)count))
                    : throw new FormatException("Discrete layout requires an integer channel count."),
                "speakers" => table.TryGetValue("speakers", out object? speakers)
                    ? new AudioSpeakerLayout(TreeReader.ArrayOf(speakers).Select(Speaker).ToArray())
                    : throw new FormatException("Speaker layout requires speaker positions."),
                null => throw new FormatException("Speaker layout requires a kind."),
                _ => throw new FormatException("Unknown speaker layout kind."),
            };
        }
        catch (ArgumentException error)
        {
            throw new FormatException(error.Message, error);
        }
    }

    public static object WriteSpeakerLayout(AudioSpeakerLayout? layout)
    {
        if (layout is null)
            return TreeWriter.Null();
        if (layout.IsDiscrete)
            return new Dictionary<string, object> { ["kind"] = "discrete", ["channels"] = TreeWriter.Of((long)layout.Channels) };
        var speakers = new List<object>(layout.Channels);
        foreach (AudioSpeaker speaker in layout.Speakers)
            speakers.Add(SpeakerNames[(int)speaker]);
        return new Dictionary<string, object> { ["kind"] = "speakers", ["speakers"] = speakers };
    }

    public static AudioEffectPreset ReadEffect(object node)
    {
        Dictionary<string, object> fields = TreeReader.TableOf(node);
        if (!fields.TryGetValue("type", out object? value) || value is not string name ||
            !Enum.TryParse(name, out AudioEffectKind kind) || kind.ToString() != name ||
            ParameterNames(kind) is not { } names)
            throw new FormatException("Effect configuration requires a built-in effect name.");
        var parameters = new List<AudioEffectParameter>();
        for (int index = 0; index < names.Length; index++)
        {
            if (fields.TryGetValue(names[index], out object? number))
                parameters.Add(new(index, Parameter(number, names[index])));
        }
        if (kind == AudioEffectKind.MultibandDynamics && fields.TryGetValue("bands", out object? bands))
            ReadBands(TreeReader.ArrayOf(bands), parameters);
        if (kind == AudioEffectKind.MultibandDynamics && fields.TryGetValue(Lookahead, out object? lookahead))
            parameters.Add(new((int)AudioMultibandDynamicsParam.LookaheadMs, Parameter(lookahead, Lookahead)));
        if (kind == AudioEffectKind.MultibandDynamics)
            ReadTop(fields, parameters);
        string? impulse = null;
        if (kind == AudioEffectKind.ConvolutionReverb)
        {
            impulse = fields.TryGetValue("ir", out object? ir) && ir is string key
                ? key
                : throw new FormatException("Convolution reverb requires an impulse-response asset.");
        }
        AudioBusId? sidechain = null;
        if (fields.TryGetValue("sidechain", out var detector))
        {
            if (kind != AudioEffectKind.MultibandDynamics || detector is not long bus || bus < 0 || bus > uint.MaxValue)
                throw new FormatException("External detector requires a multiband effect and an unsigned bus identifier.");
            sidechain = new AudioBusId((uint)bus);
        }
        return new(kind) { Parameters = parameters, ImpulseResponse = impulse, Sidechain = sidechain };
    }

    public static object WriteEffect(AudioEffectPreset effect)
    {
        string[] names = ParameterNames(effect.Kind)
            ?? throw new FormatException($"A {effect.Kind} effect has no settings form.");
        int bandParameters = effect.Kind == AudioEffectKind.MultibandDynamics ? Bands * BandNames.Length : 0;
        var fields = new Dictionary<string, object> { ["type"] = effect.Kind.ToString() };
        Dictionary<string, object>[]? bands = null;
        Dictionary<string, object>? top = null;
        bool topOn = false;
        foreach (AudioEffectParameter parameter in effect.Parameters ?? [])
        {
            if (effect.Kind == AudioEffectKind.MultibandDynamics && parameter.Index == (int)AudioMultibandDynamicsParam.LookaheadMs)
            {
                fields[Lookahead] = TreeWriter.Of(Number(parameter));
                continue;
            }
            if (effect.Kind == AudioEffectKind.MultibandDynamics && parameter.Index >= (int)AudioMultibandDynamicsParam.TopCrossoverHz)
            {
                int topIndex = parameter.Index - (int)AudioMultibandDynamicsParam.TopUpperThresholdDb;
                if (parameter.Index == (int)AudioMultibandDynamicsParam.TopCrossoverHz)
                    fields[TopCrossover] = TreeWriter.Of(Number(parameter));
                else if (parameter.Index == (int)AudioMultibandDynamicsParam.TopMix)
                    topOn = Number(parameter) > 0f;
                else if (topIndex < BandNames.Length)
                {
                    top ??= new();
                    top[BandNames[topIndex]] = TreeWriter.Of(Number(parameter));
                }
                else
                    throw new FormatException($"Parameter {parameter.Index} is not a {effect.Kind} parameter.");
                continue;
            }
            int band = parameter.Index - names.Length;
            if (band < 0)
            {
                fields[names[parameter.Index]] = TreeWriter.Of(Number(parameter));
                continue;
            }
            if (band >= bandParameters)
                throw new FormatException($"Parameter {parameter.Index} is not a {effect.Kind} parameter.");
            bands ??= [new(), new(), new()];
            bands[band / BandNames.Length][BandNames[band % BandNames.Length]] = TreeWriter.Of(Number(parameter));
        }
        if (bands != null)
            fields["bands"] = bands.ToList<object>();
        if (topOn)
            fields[TopBand] = top ?? new Dictionary<string, object>();
        if (effect.ImpulseResponse != null)
            fields["ir"] = effect.ImpulseResponse;
        if (effect.Sidechain is { } sidechain)
            fields["sidechain"] = TreeWriter.Of((long)sidechain.Value);
        return fields;
    }

    /// <summary>The three band tables of a multiband effect, at the parameters after its crossovers.</summary>
    private static void ReadBands(List<object> bands, List<AudioEffectParameter> parameters)
    {
        if (bands.Count != Bands)
            throw new FormatException("Multiband dynamics requires three bands.");
        for (int band = 0; band < Bands; band++)
        {
            Dictionary<string, object> fields = TreeReader.TableOf(bands[band]);
            for (int index = 0; index < BandNames.Length; index++)
            {
                if (fields.TryGetValue(BandNames[index], out object? value))
                    parameters.Add(new(Crossovers.Length + band * BandNames.Length + index, Parameter(value, BandNames[index])));
            }
        }
    }

    /// <summary>
    /// A multiband effect's top crossover and fourth band. A <c>top_band</c> table turns the band on,
    /// even when empty, as it does natively.
    /// </summary>
    private static void ReadTop(Dictionary<string, object> fields, List<AudioEffectParameter> parameters)
    {
        if (fields.TryGetValue(TopCrossover, out object? crossover))
            parameters.Add(new((int)AudioMultibandDynamicsParam.TopCrossoverHz, Parameter(crossover, TopCrossover)));
        if (!fields.TryGetValue(TopBand, out object? top))
            return;
        Dictionary<string, object> band = TreeReader.TableOf(top);
        for (int index = 0; index < BandNames.Length; index++)
        {
            if (band.TryGetValue(BandNames[index], out object? value))
                parameters.Add(new((int)AudioMultibandDynamicsParam.TopUpperThresholdDb + index, Parameter(value, BandNames[index])));
        }
        parameters.Add(new((int)AudioMultibandDynamicsParam.TopMix, 1f));
    }

    private static float Number(AudioEffectParameter parameter) =>
        parameter.Value.Kind == AudioEffectParameterValueKind.Float
            ? parameter.Value.FloatValue
            : throw new FormatException($"Parameter {parameter.Index} of a built-in effect must be a float.");

    private static float Parameter(object value, string name)
    {
        try
        {
            return DataValueReader.ToSingle(value);
        }
        catch (FormatException error)
        {
            throw new TreeValueException(name, error.Message, error);
        }
    }

    private static AudioSpeaker Speaker(object value)
    {
        string name = DataValueReader.ToString(value);
        int index = Array.IndexOf(SpeakerNames, name);
        return index >= 0 ? (AudioSpeaker)index : throw new FormatException($"Unknown speaker position '{name}'.");
    }

    /// <summary>
    /// The settings keys of an effect's parameters, in parameter order; a multiband effect's
    /// band parameters follow its crossovers in the band tables, its lookahead follows the bands and its top crossover
    /// and top band follow the lookahead. Null for a custom effect.
    /// </summary>
    private static string[]? ParameterNames(AudioEffectKind kind) => kind switch
    {
        AudioEffectKind.LowPass => Names<AudioLowPassParam>(),
        AudioEffectKind.HighPass => Names<AudioHighPassParam>(),
        AudioEffectKind.BandPass => Names<AudioBandPassParam>(),
        AudioEffectKind.Notch => Names<AudioNotchParam>(),
        AudioEffectKind.LowShelf => Names<AudioLowShelfParam>(),
        AudioEffectKind.HighShelf => Names<AudioHighShelfParam>(),
        AudioEffectKind.Peaking => Names<AudioPeakingParam>(),
        AudioEffectKind.Gain => Names<AudioGainParam>(),
        AudioEffectKind.Pan => Names<AudioPanParam>(),
        AudioEffectKind.Delay => Names<AudioDelayParam>(),
        AudioEffectKind.Compressor => Names<AudioCompressorParam>(),
        AudioEffectKind.Limiter => Names<AudioLimiterParam>(),
        AudioEffectKind.Gate => Names<AudioGateParam>(),
        AudioEffectKind.Reverb => Names<AudioReverbParam>(),
        AudioEffectKind.ConvolutionReverb => Names<AudioConvolutionReverbParam>(),
        AudioEffectKind.Eq => Names<AudioEqParam>(),
        AudioEffectKind.Chorus => Names<AudioChorusParam>(),
        AudioEffectKind.Flanger => Names<AudioFlangerParam>(),
        AudioEffectKind.Phaser => Names<AudioPhaserParam>(),
        AudioEffectKind.Tremolo => Names<AudioTremoloParam>(),
        AudioEffectKind.Distortion => Names<AudioDistortionParam>(),
        AudioEffectKind.Bitcrusher => Names<AudioBitcrusherParam>(),
        AudioEffectKind.PitchShift => Names<AudioPitchShiftParam>(),
        AudioEffectKind.Normalize => Names<AudioNormalizeParam>(),
        AudioEffectKind.MultibandDynamics => Crossovers,
        AudioEffectKind.Harmonizer => HarmonizerNames,
        _ => null,
    };

    /// <summary>The snake_case names of <typeparamref name="T"/>'s members, by value from zero.</summary>
    private static string[] Names<T>() where T : struct, Enum =>
        Enum.GetNames<T>().Select(JsonNamingPolicy.SnakeCaseLower.ConvertName).ToArray();
}
