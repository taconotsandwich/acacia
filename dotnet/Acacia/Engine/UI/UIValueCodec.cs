using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Immutable;
using System.Numerics;
using System.Text;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.UI;

/// <summary>
/// Compact little-endian binary codec matching <c>acacia_ui_api::value_codec</c> byte for byte.
/// </summary>
internal static class UIValueCodec
{
    internal const int MaxCodecBytes = 16 * 1024 * 1024;
    internal const int MaxCodecCount = 65_536;

    private static readonly UTF8Encoding StrictUtf8 = new(
        encoderShouldEmitUTF8Identifier: false,
        throwOnInvalidBytes: true
    );

    internal static byte[] EncodeCollectionKey(UICollectionKey key)
    {
        var writer = new ArrayBufferWriter<byte>(32);
        WriteKey(writer, key);
        return writer.WrittenSpan.ToArray();
    }

    internal static UICollectionKey DecodeCollectionKey(ReadOnlySpan<byte> bytes)
    {
        var reader = new Reader(bytes);
        UICollectionKey key = ReadKey(ref reader);
        reader.Finish();
        return key;
    }

    internal static byte[] EncodeCollectionKeys(IReadOnlyList<UICollectionKey> keys)
    {
        ArgumentNullException.ThrowIfNull(keys);
        var writer = new ArrayBufferWriter<byte>(4 + keys.Count * 16);
        WriteCount(writer, keys.Count);
        for (int i = 0; i < keys.Count; i++)
            WriteKey(writer, keys[i]);
        return writer.WrittenSpan.ToArray();
    }

    internal static UICollectionKey[] DecodeCollectionKeys(ReadOnlySpan<byte> bytes)
    {
        var reader = new Reader(bytes);
        int count = reader.ReadCount();
        var keys = new UICollectionKey[count];
        for (int i = 0; i < count; i++)
            keys[i] = ReadKey(ref reader);
        reader.Finish();
        return keys;
    }

    internal static byte[] EncodeValue(UIValue value)
    {
        ArgumentNullException.ThrowIfNull(value);
        var writer = new ArrayBufferWriter<byte>(32);
        WriteValue(writer, value);
        return writer.WrittenSpan.ToArray();
    }

    internal static UIValue DecodeValue(ReadOnlySpan<byte> bytes)
    {
        var reader = new Reader(bytes);
        UIValue value = ReadValue(ref reader);
        reader.Finish();
        return value;
    }

    internal static byte[] EncodeBindingWrites(ReadOnlySpan<UIBindingWrite> writes)
    {
        var writer = new ArrayBufferWriter<byte>(4 + writes.Length * 16);
        WriteCount(writer, writes.Length);
        for (int i = 0; i < writes.Length; i++)
        {
            WriteU32(writer, writes[i].Binding.Value);
            WriteValue(writer, writes[i].Value);
        }
        return writer.WrittenSpan.ToArray();
    }

    internal static byte[] EncodeCollectionRecords(ReadOnlySpan<UICollectionRecord> records)
    {
        var writer = new ArrayBufferWriter<byte>(4 + records.Length * 32);
        WriteCount(writer, records.Length);
        for (int i = 0; i < records.Length; i++)
            WriteRecord(writer, records[i]);
        return writer.WrittenSpan.ToArray();
    }

    internal static byte[] EncodeCollectionChanges(ReadOnlySpan<UICollectionChange> changes)
    {
        var writer = new ArrayBufferWriter<byte>(4 + changes.Length * 24);
        WriteCount(writer, changes.Length);
        for (int i = 0; i < changes.Length; i++)
            WriteChange(writer, changes[i]);
        return writer.WrittenSpan.ToArray();
    }

    internal static byte[] EncodeTextRanges(ReadOnlySpan<UITextRange> ranges)
    {
        var writer = new ArrayBufferWriter<byte>(4 + ranges.Length * 16);
        WriteCount(writer, ranges.Length);
        for (int i = 0; i < ranges.Length; i++)
        {
            ArgumentOutOfRangeException.ThrowIfNegative(ranges[i].Start, nameof(ranges));
            ArgumentOutOfRangeException.ThrowIfNegative(ranges[i].End, nameof(ranges));
            WriteU32(writer, (uint)ranges[i].Start);
            WriteU32(writer, (uint)ranges[i].End);
            WriteString(writer, ranges[i].Class ?? string.Empty);
        }
        return writer.WrittenSpan.ToArray();
    }

    internal static byte[] EncodeDrawItems(ReadOnlySpan<UIDrawItem> items)
    {
        var writer = new ArrayBufferWriter<byte>(4 + items.Length * 64);
        WriteCount(writer, items.Length);
        for (int i = 0; i < items.Length; i++)
        {
            ref readonly UIDrawItem item = ref items[i];
            EnumGuards.ThrowIfUndefined(item.Kind, nameof(item.Kind));
            EnumGuards.ThrowIfUndefined(item.FillRule, nameof(item.FillRule));
            WriteU32(writer, (uint)item.Kind);
            WriteU32(writer, (uint)item.FillRule);
            WriteF32(writer, item.Bounds.X);
            WriteF32(writer, item.Bounds.Y);
            WriteF32(writer, item.Bounds.Z);
            WriteF32(writer, item.Bounds.W);
            WriteF32(writer, item.Fill.R);
            WriteF32(writer, item.Fill.G);
            WriteF32(writer, item.Fill.B);
            WriteF32(writer, item.Fill.A);
            WriteF32(writer, item.Stroke.R);
            WriteF32(writer, item.Stroke.G);
            WriteF32(writer, item.Stroke.B);
            WriteF32(writer, item.Stroke.A);
            WriteF32(writer, item.StrokeWidth);
            WriteF32(writer, item.FontSize);
            WriteString(writer, item.Data ?? string.Empty);
        }
        return writer.WrittenSpan.ToArray();
    }

    private static void WriteChange(ArrayBufferWriter<byte> writer, UICollectionChange change)
    {
        ArgumentNullException.ThrowIfNull(change);
        switch (change.Kind)
        {
            case UICollectionDiffKind.Insert:
                WriteU8(writer, 0);
                WriteOptionalKey(writer, change.After);
                WriteRecord(
                    writer,
                    change.Record ?? throw new ArgumentException("Insert change requires a record.", nameof(change))
                );
                break;
            case UICollectionDiffKind.Update:
                WriteU8(writer, 1);
                WriteKey(writer, change.Key!);
                WriteFields(writer, change.Fields);
                break;
            case UICollectionDiffKind.Move:
                WriteU8(writer, 2);
                WriteKey(writer, change.Key!);
                WriteOptionalKey(writer, change.After);
                break;
            case UICollectionDiffKind.Remove:
                WriteU8(writer, 3);
                WriteKey(writer, change.Key!);
                break;
            case UICollectionDiffKind.Clear:
                WriteU8(writer, 4);
                break;
            default:
                throw new ArgumentOutOfRangeException(nameof(change), $"Unknown UICollectionDiffKind {change.Kind}.");
        }
    }

    private static void WriteRecord(ArrayBufferWriter<byte> writer, UICollectionRecord record)
    {
        ArgumentNullException.ThrowIfNull(record);
        WriteKey(writer, record.Key);
        WriteOptionalKey(writer, record.Parent);
        WriteFields(writer, record.Fields);
    }

    private static void WriteFields(ArrayBufferWriter<byte> writer, IReadOnlyList<UICollectionField> fields)
    {
        ArgumentNullException.ThrowIfNull(fields);
        WriteCount(writer, fields.Count);
        for (int i = 0; i < fields.Count; i++)
        {
            WriteU32(writer, fields[i].Field.Value);
            WriteValue(writer, fields[i].Value);
        }
    }

    private static void WriteOptionalKey(ArrayBufferWriter<byte> writer, UICollectionKey? key)
    {
        if (key is { } present)
        {
            WriteU8(writer, 1);
            WriteKey(writer, present);
        }
        else
        {
            WriteU8(writer, 0);
        }
    }

    private static void WriteKey(ArrayBufferWriter<byte> writer, UICollectionKey key)
    {
        ArgumentNullException.ThrowIfNull(key);
        switch (key)
        {
            case UICollectionKey.Integer(var integer):
                WriteU8(writer, 0);
                WriteI64(writer, integer);
                break;
            case UICollectionKey.Text(var text):
                WriteU8(writer, 1);
                WriteString(writer, text);
                break;
        }
    }

    private static UICollectionKey ReadKey(ref Reader reader) =>
        reader.ReadU8() switch
        {
            0 => new UICollectionKey.Integer(reader.ReadI64()),
            1 => new UICollectionKey.Text(reader.ReadString()),
            var tag => throw new InvalidDataException($"Invalid UICollectionKey discriminant {tag}."),
        };

    private static void WriteValue(ArrayBufferWriter<byte> writer, UIValue value)
    {
        ArgumentNullException.ThrowIfNull(value);
        switch (value)
        {
            case UIValue.None:
                WriteU8(writer, 0);
                break;
            case UIValue.Boolean(var b):
                WriteU8(writer, 1);
                WriteU8(writer, (byte)(b ? 1 : 0));
                break;
            case UIValue.Integer(var n):
                WriteU8(writer, 2);
                WriteI64(writer, n);
                break;
            case UIValue.Number(var d):
                WriteU8(writer, 3);
                WriteF64(writer, d);
                break;
            case UIValue.Text(var s):
                WriteU8(writer, 4);
                WriteString(writer, s ?? string.Empty);
                break;
            case UIValue.Color(var c):
                WriteU8(writer, 5);
                WriteF32(writer, c.R);
                WriteF32(writer, c.G);
                WriteF32(writer, c.B);
                WriteF32(writer, c.A);
                break;
            case UIValue.AssetId(var id):
                WriteU8(writer, 6);
                Span<byte> uuid = writer.GetSpan(16)[..16];
                UuidConvert.ToBigEndian(id.Value, uuid);
                writer.Advance(16);
                break;
            case UIValue.CollectionKey(var k):
                WriteU8(writer, 7);
                WriteKey(writer, k);
                break;
            case UIValue.CollectionKeys(var ks):
                WriteU8(writer, 8);
                int len = ks.IsDefault ? 0 : ks.Length;
                WriteCount(writer, len);
                for (int i = 0; i < len; i++)
                    WriteKey(writer, ks[i]);
                break;
            case UIValue.Vec2(var v2):
                WriteU8(writer, 9);
                WriteF32(writer, v2.X);
                WriteF32(writer, v2.Y);
                break;
            case UIValue.Vec3(var v3):
                WriteU8(writer, 10);
                WriteF32(writer, v3.X);
                WriteF32(writer, v3.Y);
                WriteF32(writer, v3.Z);
                break;
            case UIValue.Vec4(var v4):
                WriteU8(writer, 11);
                WriteF32(writer, v4.X);
                WriteF32(writer, v4.Y);
                WriteF32(writer, v4.Z);
                WriteF32(writer, v4.W);
                break;
            default:
                throw new ArgumentException($"Unsupported UIValue variant {value.GetType().Name}.", nameof(value));
        }
    }

    private static UIValue ReadValue(ref Reader reader) =>
        reader.ReadU8() switch
        {
            0 => UIValue.None.Instance,
            1 => new UIValue.Boolean(reader.ReadBool()),
            2 => new UIValue.Integer(reader.ReadI64()),
            3 => new UIValue.Number(reader.ReadF64()),
            4 => new UIValue.Text(reader.ReadString()),
            5 => new UIValue.Color(new Color(reader.ReadF32(), reader.ReadF32(), reader.ReadF32(), reader.ReadF32())),
            6 => new UIValue.AssetId(new AssetId(UuidConvert.FromBigEndian(reader.Take(16)))),
            7 => new UIValue.CollectionKey(ReadKey(ref reader)),
            8 => ReadCollectionKeysValue(ref reader),
            9 => new UIValue.Vec2(new Vector2(reader.ReadF32(), reader.ReadF32())),
            10 => new UIValue.Vec3(new Vector3(reader.ReadF32(), reader.ReadF32(), reader.ReadF32())),
            11 => new UIValue.Vec4(new Vector4(reader.ReadF32(), reader.ReadF32(), reader.ReadF32(), reader.ReadF32())),
            var tag => throw new InvalidDataException($"Invalid UIValue discriminant {tag}."),
        };

    private static UIValue.CollectionKeys ReadCollectionKeysValue(ref Reader reader)
    {
        int count = reader.ReadCount();
        var builder = ImmutableArray.CreateBuilder<UICollectionKey>(count);
        for (int i = 0; i < count; i++)
            builder.Add(ReadKey(ref reader));
        return new UIValue.CollectionKeys(builder.MoveToImmutable());
    }

    private static void WriteU8(ArrayBufferWriter<byte> writer, byte value)
    {
        writer.GetSpan(1)[0] = value;
        writer.Advance(1);
    }

    private static void WriteU32(ArrayBufferWriter<byte> writer, uint value)
    {
        BinaryPrimitives.WriteUInt32LittleEndian(writer.GetSpan(4), value);
        writer.Advance(4);
    }

    private static void WriteI64(ArrayBufferWriter<byte> writer, long value)
    {
        BinaryPrimitives.WriteInt64LittleEndian(writer.GetSpan(8), value);
        writer.Advance(8);
    }

    private static void WriteF32(ArrayBufferWriter<byte> writer, float value)
    {
        if (!float.IsFinite(value))
            throw new ArgumentException("UI codec floating-point value must be finite.");
        BinaryPrimitives.WriteSingleLittleEndian(writer.GetSpan(4), value);
        writer.Advance(4);
    }

    private static void WriteF64(ArrayBufferWriter<byte> writer, double value)
    {
        if (!double.IsFinite(value))
            throw new ArgumentException("UI codec floating-point value must be finite.");
        BinaryPrimitives.WriteDoubleLittleEndian(writer.GetSpan(8), value);
        writer.Advance(8);
    }

    private static void WriteCount(ArrayBufferWriter<byte> writer, int count)
    {
        if ((uint)count > MaxCodecCount)
            throw new ArgumentException($"UI codec list count {count} exceeded limit {MaxCodecCount}.");
        WriteU32(writer, (uint)count);
    }

    private static void WriteString(ArrayBufferWriter<byte> writer, string text)
    {
        int byteCount = StrictUtf8.GetByteCount(text);
        if (writer.WrittenCount + 4L + byteCount > MaxCodecBytes)
            throw new ArgumentException("UI codec payload exceeded maximum byte limit.");
        WriteU32(writer, (uint)byteCount);
        if (byteCount > 0)
        {
            Span<byte> dest = writer.GetSpan(byteCount)[..byteCount];
            StrictUtf8.GetBytes(text, dest);
            writer.Advance(byteCount);
        }
    }

    private ref struct Reader
    {
        private readonly ReadOnlySpan<byte> _bytes;
        private int _pos;

        internal Reader(ReadOnlySpan<byte> bytes)
        {
            if (bytes.Length > MaxCodecBytes)
                throw new InvalidDataException("UI codec payload exceeded size limit.");
            _bytes = bytes;
            _pos = 0;
        }

        internal void Finish()
        {
            if (_pos != _bytes.Length)
                throw new InvalidDataException("UI codec payload has trailing bytes.");
        }

        internal ReadOnlySpan<byte> Take(int length)
        {
            if (length < 0 || _bytes.Length - _pos < length)
                throw new InvalidDataException("UI codec payload truncated.");
            ReadOnlySpan<byte> slice = _bytes.Slice(_pos, length);
            _pos += length;
            return slice;
        }

        internal byte ReadU8() => Take(1)[0];

        internal bool ReadBool() =>
            ReadU8() switch
            {
                0 => false,
                1 => true,
                var other => throw new InvalidDataException($"Invalid UI codec bool discriminant {other}."),
            };

        internal uint ReadU32() => BinaryPrimitives.ReadUInt32LittleEndian(Take(4));

        internal long ReadI64() => BinaryPrimitives.ReadInt64LittleEndian(Take(8));

        internal float ReadF32()
        {
            float value = BinaryPrimitives.ReadSingleLittleEndian(Take(4));
            if (!float.IsFinite(value))
                throw new InvalidDataException("UI codec encountered non-finite f32.");
            return value;
        }

        internal double ReadF64()
        {
            double value = BinaryPrimitives.ReadDoubleLittleEndian(Take(8));
            if (!double.IsFinite(value))
                throw new InvalidDataException("UI codec encountered non-finite f64.");
            return value;
        }

        internal int ReadCount()
        {
            uint count = ReadU32();
            if (count > MaxCodecCount)
                throw new InvalidDataException($"UI codec list count {count} exceeded limit.");
            return (int)count;
        }

        internal string ReadString()
        {
            uint len = ReadU32();
            if (len > MaxCodecBytes)
                throw new InvalidDataException("UI codec string length exceeded limit.");
            ReadOnlySpan<byte> raw = Take((int)len);
            try
            {
                return StrictUtf8.GetString(raw);
            }
            catch (DecoderFallbackException ex)
            {
                throw new InvalidDataException("UI codec encountered invalid UTF-8.", ex);
            }
        }
    }
}
