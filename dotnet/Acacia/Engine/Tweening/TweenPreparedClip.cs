using System.Buffers;
using System.Buffers.Binary;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine.Tweening;

// This cache owns definition structure only. Runtime IDs and bindings are
// created for each playback, and never retained by the native definition.
internal sealed class TweenPreparedClip : IDisposable
{
    private const uint BindingMagic = 0x30425441;

    private readonly DefinitionLease _definition;
    private readonly (int Index, TweenClip Clip)[] _targets;
    private readonly (int Index, TweenClip Clip)[] _callbacks;

    internal static string Name(int index) => "n" + index.ToString(CultureInfo.InvariantCulture);

    internal unsafe TweenPreparedClip(TweenClip clip)
    {
        var nodes = new List<TweenClip>();
        var buffer = TweenClipBridge.Encode(clip, null, null, preparedNodes: nodes);
        var targets = new List<(int, TweenClip)>();
        var callbacks = new List<(int, TweenClip)>();
        for (int i = 0; i < nodes.Count; i++)
        {
            if (nodes[i].Target is not null)
                targets.Add((i, nodes[i]));
            if (nodes[i].Kind == TweenClip.ContentKind.Callback)
                callbacks.Add((i, nodes[i]));
        }
        _targets = targets.ToArray();
        _callbacks = callbacks.ToArray();
        ulong definition = 0;
        fixed (byte* bytes = buffer.WrittenSpan)
            TweenLease.Check(
                NativeMethods.acacia_tween_definition_create(
                    (IntPtr)bytes,
                    checked((uint)buffer.WrittenCount),
                    (IntPtr)(&definition)
                )
            );
        _definition = new(definition);
    }

    internal unsafe TweenId Play(TweenBindings bindings, ref TweenClipBridge.Registrations registered)
    {
        var writer = new BindingWriter();
        bool retained = false;
        try
        {
            writer.UInt32(BindingMagic);
            writer.UInt32((uint)_targets.Length);
            writer.UInt32((uint)_callbacks.Length);
            foreach (var (index, clip) in _targets)
            {
                writer.UInt32((uint)index);
                writer.Byte((byte)clip.ValueShape);
                writer.Target(bindings.Resolve(clip.Target!, clip.ValueShape), ref registered);
            }
            foreach (var (index, clip) in _callbacks)
            {
                ulong id = TweenCallbackRegistry.Register(clip.CallbackAction ?? bindings.Resolve(clip.CallbackName!));
                registered.Add(id);
                writer.UInt32((uint)index);
                writer.UInt64(id);
            }
            _definition.DangerousAddRef(ref retained);
            FfiTweenId played = default;
            fixed (byte* bytes = writer.Written)
                TweenLease.Check(
                    NativeMethods.acacia_tween_definition_play(
                        _definition.Id,
                        (IntPtr)bytes,
                        (uint)writer.Written.Length,
                        (IntPtr)(&played)
                    )
                );
            return new(played.Session, played.Index, played.Generation);
        }
        finally
        {
            if (retained)
                _definition.DangerousRelease();
            writer.Dispose();
        }
    }

    private ref struct BindingWriter
    {
        private byte[] _buffer;
        private int _length;

        public BindingWriter()
        {
            _buffer = ArrayPool<byte>.Shared.Rent(256);
            _length = 0;
        }

        internal readonly ReadOnlySpan<byte> Written => _buffer.AsSpan(0, _length);

        internal void Dispose() => ArrayPool<byte>.Shared.Return(_buffer);

        private Span<byte> Reserve(int count)
        {
            int length = checked(_length + count);
            if (length > 16 * 1024 * 1024)
                throw new TweenException(TweenError.InvalidComposition, "Playback bindings exceed their byte limit.");
            if (length > _buffer.Length)
            {
                var next = ArrayPool<byte>.Shared.Rent(Math.Max(length, _buffer.Length * 2));
                Written.CopyTo(next);
                ArrayPool<byte>.Shared.Return(_buffer);
                _buffer = next;
            }
            var span = _buffer.AsSpan(_length, count);
            _length = length;
            return span;
        }

        internal void Byte(byte value) => Reserve(1)[0] = value;

        internal void UInt32(uint value) => BinaryPrimitives.WriteUInt32LittleEndian(Reserve(4), value);

        internal void UInt64(ulong value) => BinaryPrimitives.WriteUInt64LittleEndian(Reserve(8), value);

        private void Text(string value)
        {
            int bytes = Encoding.UTF8.GetByteCount(value);
            if (bytes > 16 * 1024 * 1024)
                throw new TweenException(TweenError.InvalidComposition, "Binding text exceeds its byte limit.");
            UInt32((uint)bytes);
            Encoding.UTF8.GetBytes(value, Reserve(bytes));
        }

        internal void Target(TweenTargetBinding target, ref TweenClipBridge.Registrations registered, int depth = 0)
        {
            if (depth > 64)
                throw new TweenException(TweenError.InvalidComposition);
            if (target.Source is { } source)
            {
                Byte(3);
                Byte((byte)target.SourceShape);
                Byte(target.Mask);
                Target(source, ref registered, depth + 1);
            }
            else if (target.Output is { } output)
            {
                ulong callback = TweenCallbackRegistry.RegisterOutput(output);
                registered.Add(callback);
                Byte(4);
                UInt64(output.Id);
                UInt64(callback);
            }
            else if (target.Adapter is { } adapter)
            {
                switch (adapter.Kind)
                {
                    case "audio_volume":
                        Byte(5);
                        UInt32(adapter.Voice!.Value);
                        break;
                    case "audio_pitch":
                        Byte(6);
                        UInt32(adapter.Voice!.Value);
                        break;
                    case "camera_field_of_view":
                        Byte(7);
                        UInt64(adapter.Entity!.Value);
                        break;
                    case "camera_orthographic_size":
                        Byte(8);
                        UInt64(adapter.Entity!.Value);
                        break;
                    case "material":
                        Byte(9);
                        UInt64(adapter.IdLo!.Value);
                        UInt64(adapter.IdHi!.Value);
                        Text(adapter.Parameter!);
                        break;
                    default:
                        throw new TweenException(TweenError.MissingBinding);
                }
            }
            else if (target.Transform is { } transform)
            {
                Byte(0);
                UInt64(target.Entity.Inner.Bits);
                Byte((byte)transform);
            }
            else if (target.Field is { } field)
            {
                Byte(1);
                UInt64(target.Entity.Inner.Bits);
                UInt32(field.ComponentType);
                UInt32(field.ByteOffset);
            }
            else if (target.FieldPath is { } path)
            {
                Byte(2);
                UInt64(target.Entity.Inner.Bits);
                UInt32(target.Component);
                Text(path);
            }
            else
                throw new TweenException(TweenError.MissingBinding);
        }
    }

    public void Dispose() => _definition.Dispose();

    private sealed class DefinitionLease : NativeTweenHandle
    {
        internal DefinitionLease(ulong id)
            : base(id) { }

        protected override bool ReleaseHandle() => NativeMethods.acacia_tween_definition_release(Id) == StatusCode.Ok;
    }
}
