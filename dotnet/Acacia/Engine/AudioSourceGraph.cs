using Acacia.Engine.Serialization;
using PinnedHandle = System.Runtime.InteropServices.GCHandle;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>A source graph definition shared with Rust and imported .audiosourcegraph assets.</summary>
public sealed class AudioSourceGraphDefinition
{
    private readonly Dictionary<string, object> _value;
    public AudioSourceGraphDefinition() => _value = AudioSourceGraphNode.Table(
        ("nodes", new List<object>()), ("connections", new List<object>()), ("outputs", new List<object>()));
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
        ((List<object>)_value["connections"]).Add(AudioSourceGraphNode.Table(("from", from.ToValue()), ("to", to.ToValue())));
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

    public unsafe AssetHandle<AudioSourceGraphAsset> ToAsset()
    {
        byte[] bytes = ToRuntimeBytes();
        byte* idBytes = stackalloc byte[16];
        ulong handle;
        fixed (byte* data = bytes)
            AudioInterop.Check(NativeMethods.acacia_audio_source_graph_create((IntPtr)data, (uint)bytes.Length, (IntPtr)idBytes, (IntPtr)(&handle)), "Source graph creation failed");
        try
        {
            var id = AssetId.From(UuidConvert.FromBigEndian(new ReadOnlySpan<byte>(idBytes, 16)));
            return new AssetHandle<AudioSourceGraphAsset>(AssetRef<AudioSourceGraphAsset>.From(id), handle, new AudioSourceGraphAsset(id, handle));
        }
        catch { NativeMethods.acacia_handle_release(handle); throw; }
    }

    private static unsafe AudioGraphLayout ValidateBytes(byte[] bytes, uint sampleRate, IReadOnlyDictionary<string, AudioClipAsset>? clips)
    {
        var pinned = new List<PinnedHandle>();
        try
        {
            var bindings = new FfiAudioGraphClip[clips?.Count ?? 0];
            int index = 0;
            if (clips is not null)
                foreach (var (key, clip) in clips)
                {
                    ArgumentNullException.ThrowIfNull(clip);
                    byte[] utf8 = RuntimeReferenceGuards.StrictUtf8.GetBytes(key);
                    var pin = PinnedHandle.Alloc(utf8, GCHandleType.Pinned);
                    pinned.Add(pin);
                    bindings[index++] = new() { Key = pin.AddrOfPinnedObject(), KeyLength = (uint)utf8.Length, Handle = clip.Handle };
                }
            byte[] layout;
            fixed (byte* data = bytes)
            fixed (FfiAudioGraphClip* assets = bindings)
            {
                int count = NativeMethods.acacia_audio_source_graph_validate((IntPtr)data, (uint)bytes.Length, sampleRate, (IntPtr)assets, (uint)bindings.Length, IntPtr.Zero, 0);
                if (count < 0) throw new InvalidOperationException(NativeErrors.Describe("Source graph validation failed"));
                layout = new byte[count];
                fixed (byte* output = layout)
                {
                    int written = NativeMethods.acacia_audio_source_graph_validate((IntPtr)data, (uint)bytes.Length, sampleRate, (IntPtr)assets, (uint)bindings.Length, (IntPtr)output, (uint)layout.Length);
                    if (written != count) throw new InvalidOperationException(NativeErrors.Describe("Source graph validation failed"));
                }
            }
            GC.KeepAlive(clips);
            return AudioGraphLayout.Read(layout);
        }
        finally { foreach (var pin in pinned) pin.Free(); }
    }
}

[AssetCatalogType("acacia.audio.sourcegraph")]
public sealed class AudioSourceGraphAsset : Asset
{
    private readonly AssetServerAssetState _state;
    internal AudioSourceGraphAsset(AssetId id, ulong handle) { Id = id; _state = new AssetServerAssetState(handle); }
    internal ulong Handle => _state.Handle;

    public unsafe AudioSourceGraphDefinition Definition
    {
        get
        {
            int count = NativeMethods.acacia_audio_source_graph_read(Handle, IntPtr.Zero, 0);
            if (count < 0) throw new InvalidOperationException(NativeErrors.Describe("Source graph read failed"));
            var bytes = new byte[count];
            fixed (byte* data = bytes)
            {
                int read = NativeMethods.acacia_audio_source_graph_read(Handle, (IntPtr)data, (uint)bytes.Length);
                if (read != count) throw new InvalidOperationException(NativeErrors.Describe("Source graph read failed"));
            }
            return AudioSourceGraphDefinition.FromRuntimeBytes(bytes);
        }
    }
}
