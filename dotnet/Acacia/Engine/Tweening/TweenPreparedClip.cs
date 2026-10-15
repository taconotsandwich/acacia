using System.Buffers;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text.Json;

namespace Acacia.Engine.Tweening;

// This cache owns definition structure only. Runtime IDs and bindings are
// created for each playback, and never retained by the native definition.
internal sealed class TweenPreparedClip : IDisposable
{
    private readonly DefinitionLease _definition;
    private readonly (string Name, TweenClip Clip)[] _targets;
    private readonly (string Name, TweenClip Clip)[] _callbacks;

    internal static string Name(int index) => "n" + index.ToString(CultureInfo.InvariantCulture);

    internal unsafe TweenPreparedClip(TweenClip clip)
    {
        var nodes = new List<TweenClip>();
        var buffer = TweenClipBridge.Encode(clip, null, null, preparedNodes: nodes);
        var targets = new List<(string, TweenClip)>();
        var callbacks = new List<(string, TweenClip)>();
        for (int i = 0; i < nodes.Count; i++)
        {
            if (nodes[i].Target is not null) targets.Add((Name(i), nodes[i]));
            if (nodes[i].Kind == TweenClip.ContentKind.Callback) callbacks.Add((Name(i), nodes[i]));
        }
        _targets = targets.ToArray();
        _callbacks = callbacks.ToArray();
        IntPtr definition = IntPtr.Zero;
        fixed (byte* bytes = buffer.WrittenSpan)
            TweenLease.Check(NativeMethods.acacia_tween_definition_create((IntPtr)bytes,
                checked((uint)buffer.WrittenCount), (IntPtr)(&definition)));
        _definition = new(definition);
    }

    internal unsafe IntPtr Play(TweenBindings bindings, List<ulong> registered, ulong observer)
    {
        var buffer = new ArrayBufferWriter<byte>();
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            writer.WriteStartArray("targets");
            foreach (var (name, clip) in _targets)
            {
                writer.WriteStartObject();
                writer.WriteString("name", name);
                writer.WriteNumber("kind", (byte)clip.ValueKind);
                writer.WritePropertyName("target");
                TweenClipBridge.WriteTarget(writer, bindings.Resolve(clip.Target!, clip.ValueKind), false, registered);
                writer.WriteEndObject();
            }
            writer.WriteEndArray();
            writer.WriteStartArray("callbacks");
            foreach (var (name, clip) in _callbacks)
            {
                ulong id = TweenCallbackRegistry.Register(clip.CallbackAction ?? bindings.Resolve(clip.CallbackName!));
                registered.Add(id);
                writer.WriteStartObject();
                writer.WriteString("name", name);
                writer.WriteNumber("id", id);
                writer.WriteEndObject();
            }
            writer.WriteEndArray();
            writer.WriteEndObject();
        }
        if (buffer.WrittenCount > 16 * 1024 * 1024)
            throw new TweenException(TweenError.InvalidComposition, "Playback bindings exceed their byte limit.");
        bool retained = false;
        try
        {
            _definition.DangerousAddRef(ref retained);
            IntPtr lease = IntPtr.Zero;
            fixed (byte* bytes = buffer.WrittenSpan)
                TweenLease.Check(NativeMethods.acacia_tween_definition_play(_definition.DangerousGetHandle(),
                    (IntPtr)bytes, checked((uint)buffer.WrittenCount), observer, (IntPtr)(&lease)));
            return lease;
        }
        finally { if (retained) _definition.DangerousRelease(); }
    }

    public void Dispose() => _definition.Dispose();

    private sealed class DefinitionLease : SafeHandle
    {
        internal DefinitionLease(IntPtr pointer) : base(IntPtr.Zero, true) => SetHandle(pointer);
        public override bool IsInvalid => handle == IntPtr.Zero;
        protected override bool ReleaseHandle() =>
            NativeMethods.acacia_tween_definition_release(handle) == StatusCode.Ok;
    }
}
