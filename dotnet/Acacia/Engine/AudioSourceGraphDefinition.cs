using System.Text.Json;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>A source graph definition shared with Rust and imported Audio Graph assets.</summary>
public sealed partial class AudioSourceGraphDefinition
{
    private readonly Dictionary<string, object> _value;

    public AudioSourceGraphDefinition() =>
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

    public AudioSourceGraphDefinition Node(uint id, AudioSourceGraphNode node)
    {
        ArgumentNullException.ThrowIfNull(node);
        ((List<object>)_value["nodes"]).Add(AudioSourceGraphNode.Table(("id", id), ("kind", node.Value)));
        return this;
    }

    public AudioSourceGraphDefinition Connect(AudioGraphPin from, AudioGraphPin to)
    {
        ((List<object>)_value["connections"]).Add(
            AudioSourceGraphNode.Table(("from", from.ToValue()), ("to", to.ToValue()))
        );
        return this;
    }

    public AudioSourceGraphDefinition Output(string name, AudioGraphPin source)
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

    public byte[] ToRuntimeBytes()
    {
        byte[] bytes = BinaryValueWriter.EncodeTable(_value);
        _ = ValidateBytes(bytes, 0, null);
        return bytes;
    }

    public static AudioSourceGraphDefinition FromRuntimeBytes(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        _ = ValidateBytes(bytes, 0, null);
        return new(BinaryValueReader.DecodeTable(bytes));
    }

    public unsafe AssetHandle<AudioSourceGraphDefinitionAsset> ToAsset()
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
            var id = AssetId.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)));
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
}
