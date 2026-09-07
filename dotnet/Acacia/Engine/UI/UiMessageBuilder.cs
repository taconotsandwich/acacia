using System.Buffers.Binary;
using System.Text;

namespace Acacia.Engine.UI;

internal sealed partial class UiMessageBuilder
{
    private readonly List<byte> _bytes = new(new byte[48]);
    internal static void U32(byte[] bytes, int offset, uint value) => BinaryPrimitives.WriteUInt32LittleEndian(bytes.AsSpan(offset), value);
    internal static void U64(byte[] bytes, int offset, ulong value) => BinaryPrimitives.WriteUInt64LittleEndian(bytes.AsSpan(offset), value);
    internal static void F32(byte[] bytes, int offset, float value)
    {
        if (!float.IsFinite(value)) throw new ArgumentOutOfRangeException(nameof(value));
        U32(bytes, offset, BitConverter.SingleToUInt32Bits(value));
    }
    internal static void Element(byte[] bytes, int offset, UiElementId value)
    {
        U64(bytes, offset + UiAbi.UiElementId.slot, value.Slot);
        U32(bytes, offset + UiAbi.UiElementId.generation, value.Generation);
    }
    internal static void OptionalElement(byte[] bytes, int offset, UiElementId? value)
    {
        if (value is not { } element) return;
        U32(bytes, offset, 1);
        Element(bytes, offset + UiAbi.UiOptionElementId.value, element);
    }
    internal uint Push(ReadOnlySpan<byte> bytes, int align)
    {
        if (bytes.IsEmpty) return 0;
        int padding = (align - _bytes.Count % align) % align;
        if ((long)_bytes.Count + padding + bytes.Length > 64 * 1024 * 1024) throw new ArgumentOutOfRangeException(nameof(bytes));
        for (int i = 0; i < padding; i++) _bytes.Add(0);
        uint offset = (uint)_bytes.Count;
        _bytes.AddRange(bytes.ToArray());
        return offset;
    }
    internal void Text(byte[] target, int offset, string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        U32(target, offset, Push(bytes, 1));
        U32(target, offset + 4, (uint)bytes.Length);
    }
    internal void Key(byte[] target, int offset, UiCollectionKey key)
    {
        U32(target, offset + UiAbi.UiCollectionKey.kind, (uint)key.Kind);
        switch (key.Kind)
        {
            case UiCollectionKeyKind.Integer:
                U64(target, offset + UiAbi.UiCollectionKey.integer, unchecked((ulong)key.Integer));
                break;
            case UiCollectionKeyKind.Text:
                Text(target, offset + UiAbi.UiCollectionKey.text, key.Text);
                break;
            default: throw new ArgumentOutOfRangeException(nameof(key));
        }
    }
    internal void OptionalKey(byte[] target, int offset, UiCollectionKey? value)
    {
        if (value is not { } key) return;
        U32(target, offset, 1);
        Key(target, offset + UiAbi.UiOptionCollectionKey.value, key);
    }
    internal void Keys(byte[] target, int offset, IReadOnlyList<UiCollectionKey> keys)
    {
        ArgumentNullException.ThrowIfNull(keys);
        byte[] list = new byte[checked(keys.Count * UiAbi.UiCollectionKey.Size)];
        for (int i = 0; i < keys.Count; i++) Key(list, i * UiAbi.UiCollectionKey.Size, keys[i]);
        U32(target, offset, Push(list, UiAbi.UiCollectionKey.Align));
        U32(target, offset + 4, (uint)keys.Count);
    }
    internal void Value(byte[] target, int offset, UiValue value)
    {
        ArgumentNullException.ThrowIfNull(value);
        U32(target, offset, (uint)value.Kind);
        offset += UiAbi.UiValue.Payload;
        switch (value)
        {
            case UiValue.None: break;
            case UiValue.Boolean v: target[offset] = v.Value ? (byte)1 : (byte)0; break;
            case UiValue.Integer v: U64(target, offset, unchecked((ulong)v.Value)); break;
            case UiValue.Number v:
                if (!double.IsFinite(v.Value)) throw new ArgumentOutOfRangeException(nameof(value));
                U64(target, offset, BitConverter.DoubleToUInt64Bits(v.Value)); break;
            case UiValue.Text v: Text(target, offset, v.Value); break;
            case UiValue.Color v:
                F32(target, offset, v.Value.X); F32(target, offset + 4, v.Value.Y);
                F32(target, offset + 8, v.Value.Z); F32(target, offset + 12, v.Value.W); break;
            case UiValue.AssetId v: v.Value.TryWriteBytes(target.AsSpan(offset, 16), bigEndian: true, out _); break;
            case UiValue.CollectionKey v: Key(target, offset, v.Value); break;
            case UiValue.CollectionKeys v: Keys(target, offset, v.Values); break;
            default: throw new ArgumentOutOfRangeException(nameof(value));
        }
    }
    internal void Style(byte[] target, int offset, UiStyleValue value)
    {
        byte[] encoded = new byte[UiAbi.UiStyleValue.Size];
        value.WriteTo(encoded);
        byte[] arena = value.Arena.ToArray();
        int payload = UiAbi.UiStyleValue.Payload;
        int? reference = value.Kind switch
        {
            UiStyleValueKind.String or UiStyleValueKind.TrackList or UiStyleValueKind.TransformList
                or UiStyleValueKind.ShadowList or UiStyleValueKind.FilterList or UiStyleValueKind.TimingFunctionList
                or UiStyleValueKind.PropertyIdList or UiStyleValueKind.AnimationNameList => payload,
            UiStyleValueKind.Gradient => payload + UiAbi.UiGradient.stops,
            UiStyleValueKind.ClipPath when BinaryPrimitives.ReadUInt32LittleEndian(encoded.AsSpan(payload)) == UiAbi.UiClipPath.Polygon =>
                payload + UiAbi.UiClipPath.Payload + UiAbi.UiClipPolygon.points,
            _ => null,
        };
        uint start = (uint)((_bytes.Count + 7) & ~7);
        if (value.Kind == UiStyleValueKind.AnimationNameList)
        {
            int at = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(encoded.AsSpan(payload)));
            int count = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(encoded.AsSpan(payload + 4)));
            for (int i = 0; i < count; i++) Relocate(arena, checked(at + i * UiAbi.UiStringRef.Size), start);
        }
        if (reference is int referenceOffset) Relocate(encoded, referenceOffset, start);
        Push(arena, 8);
        encoded.CopyTo(target, offset);
    }
    private static void Relocate(byte[] bytes, int at, uint delta)
    {
        if (BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(at + 4)) == 0) return;
        uint offset = BinaryPrimitives.ReadUInt32LittleEndian(bytes.AsSpan(at));
        U32(bytes, at, checked(offset + delta));
    }
    internal byte[] Finish(uint kind, byte[] arguments)
    {
        byte[] command = new byte[UiAbi.UiPresentationCommand.Size];
        U32(command, 0, kind);
        arguments.CopyTo(command, UiAbi.UiPresentationCommand.Payload);
        uint commands = Push(command, UiAbi.UiPresentationCommand.Align);
        byte[] message = _bytes.ToArray();
        U32(message, 0, UiAbi.Schema);
        U32(message, 4, UiAbi.UiMessageRootKind.PresentationCommands);
        U32(message, 8, (uint)message.Length);
        U32(message, 12, 32);
        U32(message, 16, (uint)UiAbi.UiPresentationCommands.Size);
        U32(message, 20, 48);
        U32(message, 24, (uint)message.Length - 48);
        U32(message, 32 + UiAbi.UiPresentationCommands.commands, commands);
        U32(message, 36 + UiAbi.UiPresentationCommands.commands, 1);
        return message;
    }
}
