using System.Buffers;
using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.Input;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.UI;

internal sealed partial class UIMessageBuilder : IDisposable
{
    private const int MaxMessageBytes = 64 * 1024 * 1024;
    private byte[] _bytes = ArrayPool<byte>.Shared.Rent(256);
    private int _length = 48;

    internal UIMessageBuilder() => _bytes.AsSpan(0, _length).Clear();

    public void Dispose()
    {
        if (_bytes.Length == 0)
            return;
        ArrayPool<byte>.Shared.Return(_bytes);
        _bytes = [];
        _length = 0;
    }

    private int Reserve(int length, int align)
    {
        ObjectDisposedException.ThrowIf(_bytes.Length == 0, this);
        int padding = (align - _length % align) % align;
        long end = (long)_length + padding + length;
        if (end > MaxMessageBytes)
            throw new ArgumentOutOfRangeException(nameof(length));
        if (end > _bytes.Length)
        {
            byte[] previous = _bytes;
            _bytes = ArrayPool<byte>.Shared.Rent(
                (int)Math.Max(end, Math.Min((long)previous.Length * 2, MaxMessageBytes))
            );
            previous.AsSpan(0, _length).CopyTo(_bytes);
            ArrayPool<byte>.Shared.Return(previous);
        }
        _bytes.AsSpan(_length, padding).Clear();
        int offset = _length + padding;
        _length = (int)end;
        return offset;
    }

    internal static void U32(Span<byte> bytes, int offset, uint value) =>
        BinaryPrimitives.WriteUInt32LittleEndian(bytes[offset..], value);

    internal static void U64(Span<byte> bytes, int offset, ulong value) =>
        BinaryPrimitives.WriteUInt64LittleEndian(bytes[offset..], value);

    internal static void F32(Span<byte> bytes, int offset, float value)
    {
        if (!float.IsFinite(value))
            throw new ArgumentOutOfRangeException(nameof(value));
        U32(bytes, offset, BitConverter.SingleToUInt32Bits(value));
    }

    internal static void Element(Span<byte> bytes, int offset, UIElementId value)
    {
        U64(bytes, offset + UIAbi.UIElementId.slot, value.Slot);
        U32(bytes, offset + UIAbi.UIElementId.generation, value.Generation);
    }

    internal static void OptionalElement(Span<byte> bytes, int offset, UIElementId? value)
    {
        if (value is not { } element)
            return;
        U32(bytes, offset, 1);
        Element(bytes, offset + UIAbi.UIOptionElementId.value, element);
    }

    internal uint Push(ReadOnlySpan<byte> bytes, int align)
    {
        if (bytes.IsEmpty)
            return 0;
        int offset = Reserve(bytes.Length, align);
        bytes.CopyTo(_bytes.AsSpan(offset, bytes.Length));
        return (uint)offset;
    }

    internal void Text(Span<byte> target, int offset, string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        int length = Encoding.UTF8.GetByteCount(text);
        int start = length == 0 ? 0 : Reserve(length, 1);
        if (length != 0)
            Encoding.UTF8.GetBytes(text, _bytes.AsSpan(start, length));
        U32(target, offset, (uint)start);
        U32(target, offset + 4, (uint)length);
    }

    internal void Key(Span<byte> target, int offset, UICollectionKey key)
    {
        U32(target, offset + UIAbi.UICollectionKey.kind, (uint)key.Kind);
        switch (key.Kind)
        {
            case UICollectionKeyKind.Integer:
                U64(target, offset + UIAbi.UICollectionKey.integer, unchecked((ulong)key.Integer));
                break;
            case UICollectionKeyKind.Text:
                Text(target, offset + UIAbi.UICollectionKey.text, key.Text);
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(key));
        }
    }

    internal void OptionalKey(Span<byte> target, int offset, UICollectionKey? value)
    {
        if (value is not { } key)
            return;
        U32(target, offset, 1);
        Key(target, offset + UIAbi.UIOptionCollectionKey.value, key);
    }

    internal void Keys(Span<byte> target, int offset, IReadOnlyList<UICollectionKey> keys)
    {
        ArgumentNullException.ThrowIfNull(keys);
        byte[] list = new byte[checked(keys.Count * UIAbi.UICollectionKey.Size)];
        for (int i = 0; i < keys.Count; i++)
            Key(list, i * UIAbi.UICollectionKey.Size, keys[i]);
        U32(target, offset, Push(list, UIAbi.UICollectionKey.Align));
        U32(target, offset + 4, (uint)keys.Count);
    }

    internal void Value(Span<byte> target, int offset, UIValue value)
    {
        ArgumentNullException.ThrowIfNull(value);
        U32(target, offset, (uint)value.Kind);
        offset += UIAbi.UIValue.Payload;
        switch (value)
        {
            case UIValue.None:
                break;
            case UIValue.Boolean v:
                target[offset] = v.Value ? (byte)1 : (byte)0;
                break;
            case UIValue.Integer v:
                U64(target, offset, unchecked((ulong)v.Value));
                break;
            case UIValue.Number v:
                if (!double.IsFinite(v.Value))
                    throw new ArgumentOutOfRangeException(nameof(value));
                U64(target, offset, BitConverter.DoubleToUInt64Bits(v.Value));
                break;
            case UIValue.Text v:
                Text(target, offset, v.Value);
                break;
            case UIValue.Color v:
                F32(target, offset, v.Value.R);
                F32(target, offset + 4, v.Value.G);
                F32(target, offset + 8, v.Value.B);
                F32(target, offset + 12, v.Value.A);
                break;
            case UIValue.AssetId v:
                UuidConvert.ToBigEndian(v.Value, target.Slice(offset, 16));
                break;
            case UIValue.CollectionKey v:
                Key(target, offset, v.Value);
                break;
            case UIValue.CollectionKeys v:
                Keys(target, offset, v.Values);
                break;
            case UIValue.Vec2 v:
                F32(target, offset, v.Value.X);
                F32(target, offset + 4, v.Value.Y);
                break;
            case UIValue.Vec3 v:
                F32(target, offset, v.Value.X);
                F32(target, offset + 4, v.Value.Y);
                F32(target, offset + 8, v.Value.Z);
                break;
            case UIValue.Vec4 v:
                F32(target, offset, v.Value.X);
                F32(target, offset + 4, v.Value.Y);
                F32(target, offset + 8, v.Value.Z);
                F32(target, offset + 12, v.Value.W);
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(value));
        }
    }

    internal void ControlProperty(Span<byte> target, int offset, UIPropertyValue value)
    {
        Span<byte> encoded = stackalloc byte[UIAbi.UIPropertyValue.Size];
        value.WriteTo(encoded);
        Span<byte> payload = encoded[UIAbi.UIPropertyValue.Payload..];
        if (UIPropertyValueLayout.Of(value.Kind) is { } layout)
        {
            // The value's references are local to its own arena until here.
            uint start = Push(value.Arena, 8);
            if (layout.Text != UIPropertyValueLayout.NoText)
            {
                Span<byte> arena = _bytes.AsSpan((int)start, value.Arena.Length);
                int at = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(payload[layout.Reference..]));
                int count = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(payload[(layout.Reference + 4)..]));
                for (int i = 0; i < count; i++)
                    Relocate(arena, checked(at + i * layout.RecordBytes + layout.Text), start);
            }
            Relocate(payload, layout.Reference, start);
        }
        encoded.CopyTo(target[offset..]);
    }

    private static void Relocate(Span<byte> bytes, int at, uint delta)
    {
        if (BinaryPrimitives.ReadUInt32LittleEndian(bytes[(at + 4)..]) == 0)
            return;
        uint offset = BinaryPrimitives.ReadUInt32LittleEndian(bytes[at..]);
        U32(bytes, at, checked(offset + delta));
    }

    internal ReadOnlySpan<byte> Finish(uint kind, ReadOnlySpan<byte> arguments)
    {
        int commands = Reserve(UIAbi.UIPresentationCommand.Size, UIAbi.UIPresentationCommand.Align);
        Span<byte> command = _bytes.AsSpan(commands, UIAbi.UIPresentationCommand.Size);
        command.Clear();
        U32(command, 0, kind);
        arguments.CopyTo(command[UIAbi.UIPresentationCommand.Payload..]);
        Span<byte> message = _bytes.AsSpan(0, _length);
        U32(message, 0, UIAbi.Schema);
        U32(message, 4, UIAbi.UIMessageRootKind.PresentationCommands);
        U32(message, 8, (uint)message.Length);
        U32(message, 12, 32);
        U32(message, 16, (uint)UIAbi.UIPresentationCommands.Size);
        U32(message, 20, 48);
        U32(message, 24, (uint)message.Length - 48);
        U32(message, 32 + UIAbi.UIPresentationCommands.commands, (uint)commands);
        U32(message, 36 + UIAbi.UIPresentationCommands.commands, 1);
        return message;
    }

    private void Fields(Span<byte> target, int offset, IReadOnlyList<UICollectionField> fields)
    {
        ArgumentNullException.ThrowIfNull(fields);
        byte[] values = new byte[checked(fields.Count * UIAbi.UICollectionFieldValue.Size)];
        for (int i = 0; i < fields.Count; i++)
        {
            int at = i * UIAbi.UICollectionFieldValue.Size;
            U32(values, at + UIAbi.UICollectionFieldValue.field, fields[i].Field.Value);
            Value(values, at + UIAbi.UICollectionFieldValue.value, fields[i].Value);
        }
        U32(target, offset, Push(values, UIAbi.UICollectionFieldValue.Align));
        U32(target, offset + 4, (uint)fields.Count);
    }

    internal void Record(Span<byte> target, int offset, UICollectionRecord record)
    {
        ArgumentNullException.ThrowIfNull(record);
        Key(target, offset + UIAbi.UICollectionRecord.key, record.Key);
        OptionalKey(target, offset + UIAbi.UICollectionRecord.parent, record.Parent);
        Fields(target, offset + UIAbi.UICollectionRecord.fields, record.Fields);
    }

    internal void Change(Span<byte> target, int offset, UICollectionChange change)
    {
        ArgumentNullException.ThrowIfNull(change);
        U32(target, offset, (uint)change.Kind);
        offset += UIAbi.UICollectionChange.Payload;
        switch (change.Kind)
        {
            case UICollectionDiffKind.Insert:
                OptionalKey(target, offset + UIAbi.UICollectionInsert.after_key, change.After);
                Record(target, offset + UIAbi.UICollectionInsert.record, change.Record!);
                break;
            case UICollectionDiffKind.Update:
                Key(target, offset + UIAbi.UICollectionUpdate.key, change.Key);
                Fields(target, offset + UIAbi.UICollectionUpdate.fields, change.Fields);
                break;
            case UICollectionDiffKind.Move:
                Key(target, offset + UIAbi.UICollectionMove.key, change.Key);
                OptionalKey(target, offset + UIAbi.UICollectionMove.after_key, change.After);
                break;
            case UICollectionDiffKind.Remove:
                Key(target, offset, change.Key);
                break;
            case UICollectionDiffKind.Clear:
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(change));
        }
    }
}
