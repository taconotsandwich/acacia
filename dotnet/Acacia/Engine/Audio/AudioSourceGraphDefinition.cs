using System.Globalization;
using System.Text.Json;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Audio;

/// <summary>A source graph definition shared with Rust and imported Audio Graph assets.</summary>
public sealed partial class AudioSourceGraphDefinition
{
    private readonly Dictionary<string, object> _value;

    internal AudioSourceGraphDefinition() =>
        _value = AudioSourceGraphNode.Table(
            ("nodes", new List<object>()),
            ("connections", new List<object>()),
            ("outputs", new List<object>())
        );

    private AudioSourceGraphDefinition(Dictionary<string, object> value)
    {
        _value = value;
        _value.TryAdd("connections", new List<object>());
    }

    internal AudioSourceGraphDefinition Node(uint id, AudioSourceGraphNode node)
    {
        ArgumentNullException.ThrowIfNull(node);
        ((List<object>)_value["nodes"]).Add(AudioSourceGraphNode.Table(("id", id), ("kind", node.Value)));
        return this;
    }

    internal AudioSourceGraphDefinition Connect(AudioGraphPin from, AudioGraphPin to)
    {
        ((List<object>)_value["connections"]).Add(
            AudioSourceGraphNode.Table(("from", from.ToValue()), ("to", to.ToValue()))
        );
        return this;
    }

    internal AudioSourceGraphDefinition Output(string name, AudioGraphPin source)
    {
        ((List<object>)_value["outputs"]).Add(AudioSourceGraphNode.Table(("name", name), ("source", source.ToValue())));
        return this;
    }

    /// <summary>Validates shape and returns typed interfaces, node pins and execution order.</summary>
    public AudioGraphLayout Validate() => ValidateBytes(BinaryValueWriter.EncodeTable(_value), 0, null);

    /// <summary>Also checks clip references, channel counts, and frequency against the mixer rate.</summary>
    public AudioGraphLayout Validate(uint sampleRate, IReadOnlyDictionary<string, AudioClipAsset>? clips = null)
    {
        ArgumentOutOfRangeException.ThrowIfZero(sampleRate);
        return ValidateBytes(BinaryValueWriter.EncodeTable(_value), sampleRate, clips);
    }

    internal byte[] ToRuntimeBytes()
    {
        byte[] bytes = BinaryValueWriter.EncodeTable(_value);
        _ = ValidateBytes(bytes, 0, null);
        return bytes;
    }

    internal static AudioSourceGraphDefinition FromRuntimeBytes(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        _ = ValidateBytes(bytes, 0, null);
        return new(BinaryValueReader.DecodeTable(bytes));
    }

    internal unsafe AssetHandle<AudioSourceGraphDefinitionAsset> ToAsset()
    {
        byte[] bytes = ToRuntimeBytes();
        byte* idBytes = stackalloc byte[16];
        ulong handle;
        fixed (byte* data = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_source_graph_create(
                    (IntPtr)data,
                    (uint)bytes.Length,
                    (IntPtr)idBytes,
                    (IntPtr)(&handle)
                ),
                "Source graph creation failed"
            );
        try
        {
            var id = AssetId.FromUuid(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)));
            return new AssetHandle<AudioSourceGraphDefinitionAsset>(
                AssetRef<AudioSourceGraphDefinitionAsset>.From(id),
                handle,
                new AudioSourceGraphDefinitionAsset(id, handle)
            );
        }
        catch
        {
            NativeMethods.acacia_asset_handle_release(handle);
            throw;
        }
    }

    private static unsafe AudioGraphLayout ValidateBytes(
        byte[] bytes,
        uint sampleRate,
        IReadOnlyDictionary<string, AudioClipAsset>? clips
    )
    {
        using var scope = new AudioGraphClipScope(clips);
        byte[] layout;
        fixed (byte* data = bytes)
        fixed (FfiAudioGraphClip* assets = scope.Bindings)
        {
            int count = NativeMethods.acacia_audio_source_graph_validate(
                (IntPtr)data,
                (uint)bytes.Length,
                sampleRate,
                (IntPtr)assets,
                (uint)scope.Bindings.Length,
                IntPtr.Zero,
                0
            );
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Source graph validation failed"));
            layout = new byte[count];
            fixed (byte* output = layout)
            {
                int written = NativeMethods.acacia_audio_source_graph_validate(
                    (IntPtr)data,
                    (uint)bytes.Length,
                    sampleRate,
                    (IntPtr)assets,
                    (uint)scope.Bindings.Length,
                    (IntPtr)output,
                    (uint)layout.Length
                );
                if (written != count)
                    throw new InvalidOperationException(NativeErrors.Describe("Source graph validation failed"));
            }
        }
        GC.KeepAlive(clips);
        return AudioGraphLayout.Read(layout);
    }

    internal JsonElement CopyJson()
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
            WriteJsonValue(writer, _value);
        using var document = JsonDocument.Parse(stream.ToArray());
        return document.RootElement.Clone();
    }

    private static void WriteJsonValue(Utf8JsonWriter writer, object value)
    {
        switch (value)
        {
            case IReadOnlyDictionary<string, object> table:
                writer.WriteStartObject();
                foreach (var (name, item) in table)
                {
                    writer.WritePropertyName(name);
                    WriteJsonValue(writer, item);
                }
                writer.WriteEndObject();
                break;
            case IEnumerable<object> array:
                writer.WriteStartArray();
                foreach (var item in array)
                    WriteJsonValue(writer, item);
                writer.WriteEndArray();
                break;
            case string text:
                writer.WriteStringValue(text);
                break;
            case bool boolean:
                writer.WriteBooleanValue(boolean);
                break;
            case byte number:
                writer.WriteNumberValue(number);
                break;
            case ushort number:
                writer.WriteNumberValue(number);
                break;
            case uint number:
                writer.WriteNumberValue(number);
                break;
            case ulong number:
                writer.WriteNumberValue(number);
                break;
            case int number:
                writer.WriteNumberValue(number);
                break;
            case long number:
                writer.WriteNumberValue(number);
                break;
            case float number:
                writer.WriteNumberValue(number);
                break;
            case double number:
                writer.WriteNumberValue(number);
                break;
            default:
                throw new ArgumentException("Unsupported source graph value.", nameof(value));
        }
    }

    /// <summary>Copies this definition with checked defaults for named value inputs.</summary>
    internal AudioSourceGraphDefinition WithPreset(IReadOnlyDictionary<string, AudioGraphValue> preset)
    {
        ArgumentNullException.ThrowIfNull(preset);
        var request = AudioSourceGraphNode.Table(("definition", _value), ("preset", PresetValues(preset)));
        return new(Transform(request, false));
    }

    /// <summary>
    /// Inserts independent nodes. Bound inputs read parent output pins; unbound value/trigger
    /// inputs become scope.name. Audio inputs require bindings. Errors leave this definition unchanged.
    /// </summary>
    internal AudioGraphComposition Compose(
        string scope,
        AudioSourceGraphDefinition subgraph,
        IReadOnlyDictionary<string, AudioGraphPin>? bindings = null,
        IReadOnlyDictionary<string, AudioGraphValue>? preset = null
    )
    {
        ArgumentNullException.ThrowIfNull(scope);
        ArgumentNullException.ThrowIfNull(subgraph);
        var request = AudioSourceGraphNode.Table(
            ("definition", _value),
            ("subgraph", subgraph._value),
            ("namespace", scope),
            (
                "bindings",
                bindings?.ToDictionary(pair => pair.Key, pair => (object)pair.Value.ToValue(), StringComparer.Ordinal)
                    ?? new Dictionary<string, object>()
            ),
            ("preset", PresetValues(preset))
        );
        var result = Transform(request, true);
        var composition = (IReadOnlyDictionary<string, object>)result["composition"];
        var outputs = ((IReadOnlyDictionary<string, object>)composition["outputs"]).ToDictionary(
            pair => pair.Key,
            pair =>
            {
                var pin = (IReadOnlyDictionary<string, object>)pair.Value;
                return new AudioGraphPin(checked((uint)(long)pin["node"]), (string)pin["pin"]);
            },
            StringComparer.Ordinal
        );
        var inputs = ((IReadOnlyDictionary<string, object>)composition["inputs"]).ToDictionary(
            pair => pair.Key,
            pair => (string)pair.Value,
            StringComparer.Ordinal
        );
        var nodes = ((IReadOnlyDictionary<string, object>)composition["nodes"]).ToDictionary(
            pair => uint.Parse(pair.Key, CultureInfo.InvariantCulture),
            pair => checked((uint)(long)pair.Value)
        );
        var definition = (Dictionary<string, object>)result["definition"];
        _value.Clear();
        foreach (var pair in definition)
            _value.Add(pair.Key, pair.Value);
        return new(outputs, inputs, nodes);
    }

    private static Dictionary<string, object> PresetValues(IReadOnlyDictionary<string, AudioGraphValue>? preset) =>
        preset?.ToDictionary(pair => pair.Key, pair => (object)pair.Value.ToValue(), StringComparer.Ordinal)
        ?? new Dictionary<string, object>();

    private static unsafe Dictionary<string, object> Transform(Dictionary<string, object> request, bool compose)
    {
        var bytes = BinaryValueWriter.EncodeTable(request);
        fixed (byte* data = bytes)
        {
            int count = compose
                ? NativeMethods.acacia_audio_source_graph_compose((IntPtr)data, (uint)bytes.Length, IntPtr.Zero, 0)
                : NativeMethods.acacia_audio_source_graph_preset((IntPtr)data, (uint)bytes.Length, IntPtr.Zero, 0);
            if (count < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Source graph composition failed"));
            var output = new byte[count];
            fixed (byte* destination = output)
            {
                int written = compose
                    ? NativeMethods.acacia_audio_source_graph_compose(
                        (IntPtr)data,
                        (uint)bytes.Length,
                        (IntPtr)destination,
                        (uint)count
                    )
                    : NativeMethods.acacia_audio_source_graph_preset(
                        (IntPtr)data,
                        (uint)bytes.Length,
                        (IntPtr)destination,
                        (uint)count
                    );
                if (written != count)
                    throw new InvalidOperationException(NativeErrors.Describe("Source graph composition failed"));
            }
            return BinaryValueReader.DecodeTable(output);
        }
    }

    /// <summary>
    /// Resolve assets and compile off the audio thread. Requires an audio output; an optional finished trigger begins
    /// the configured tail.
    /// </summary>
    public AudioSourceGraph Prepare(
        uint sampleRate,
        AudioSourceGraphOptions? options = null,
        IReadOnlyDictionary<string, AudioClipAsset>? clips = null
    )
    {
        using AudioMemory memory = AudioMemory.FromRuntime();
        return Prepare(memory, sampleRate, options, clips);
    }

    internal unsafe AudioSourceGraph Prepare(
        AudioMemory memory,
        uint sampleRate,
        AudioSourceGraphOptions? options = null,
        IReadOnlyDictionary<string, AudioClipAsset>? clips = null
    )
    {
        ArgumentNullException.ThrowIfNull(memory);
        ulong owner = memory.RequireHandle();
        ArgumentOutOfRangeException.ThrowIfZero(sampleRate);
        var limits = options ?? new AudioSourceGraphOptions();
        limits.Validate();
        byte[] bytes = ToRuntimeBytes();
        var layout = ValidateBytes(bytes, sampleRate, clips);
        using var scope = new AudioGraphClipScope(clips);
        ulong handle;
        fixed (byte* data = bytes)
        fixed (FfiAudioGraphClip* bindings = scope.Bindings)
            AudioInterop.Check(
                NativeMethods.acacia_audio_source_graph_prepare(
                    owner,
                    (IntPtr)data,
                    (uint)bytes.Length,
                    sampleRate,
                    limits.TailSeconds,
                    limits.ControlCapacity,
                    (IntPtr)bindings,
                    (uint)scope.Bindings.Length,
                    (IntPtr)(&handle)
                ),
                "Source graph preparation failed"
            );
        GC.KeepAlive(clips);
        GC.KeepAlive(memory);
        return new AudioSourceGraph(handle, sampleRate, limits, layout);
    }
}
