using System.Buffers;
using System.Buffers.Binary;
using Acacia.Engine.Input;

namespace Acacia.Engine.Serialization;

internal static class BinaryValueWriter
{
    private const byte TagString = BinaryValueReader.TagString;
    private const byte TagInteger = BinaryValueReader.TagInteger;
    private const byte TagFloat = BinaryValueReader.TagFloat;
    private const byte TagBoolean = BinaryValueReader.TagBoolean;
    private const byte TagDatetime = BinaryValueReader.TagDatetime;
    private const byte TagArray = BinaryValueReader.TagArray;
    private const byte TagTable = BinaryValueReader.TagTable;

    internal static byte[] EncodeTable(IReadOnlyDictionary<string, object> table) => EncodeValue(table);

    internal static byte[] EncodeValue(object value)
    {
        var writer = new ArrayBufferWriter<byte>();
        WriteBytes(writer, BinaryValueReader.Magic);
        WriteU16(writer, BinaryValueReader.Format);
        WriteValue(writer, value, 0);
        return writer.WrittenSpan.ToArray();
    }

    private static void WriteValue(ArrayBufferWriter<byte> writer, object value, int depth)
    {
        // The reader rejects a value nested past the limit, so writing one would only fail later.
        if (depth > BinaryValueReader.MaxDepth)
            throw new InvalidOperationException(
                $"Binary value nesting exceeds the {BinaryValueReader.MaxDepth} level limit."
            );

        switch (value)
        {
            case string text:
                WriteByte(writer, TagString);
                WriteString(writer, text);
                return;
            case AvalDatetime datetime:
                WriteByte(writer, TagDatetime);
                WriteString(writer, datetime.Text);
                return;
            case bool boolean:
                WriteByte(writer, TagBoolean);
                WriteByte(writer, boolean ? (byte)1 : (byte)0);
                return;
            case byte integer:
                WriteInteger(writer, integer);
                return;
            case sbyte integer:
                WriteInteger(writer, integer);
                return;
            case short integer:
                WriteInteger(writer, integer);
                return;
            case ushort integer:
                WriteInteger(writer, integer);
                return;
            case int integer:
                WriteInteger(writer, integer);
                return;
            case uint integer:
                WriteInteger(writer, integer);
                return;
            case long integer:
                WriteInteger(writer, integer);
                return;
            case float number:
                WriteFloat(writer, number);
                return;
            case double number:
                WriteFloat(writer, number);
                return;
            case IReadOnlyList<object> items:
                WriteArray(writer, items, depth);
                return;
            case IReadOnlyDictionary<string, object> table:
                WriteTable(writer, table, depth);
                return;
            default:
                throw new InvalidOperationException(
                    $"Binary value cannot encode runtime type '{value.GetType().FullName}'."
                );
        }
    }

    private static void WriteInteger(ArrayBufferWriter<byte> writer, long value)
    {
        WriteByte(writer, TagInteger);
        Span<byte> bytes = writer.GetSpan(sizeof(long));
        BinaryPrimitives.WriteInt64LittleEndian(bytes, value);
        writer.Advance(sizeof(long));
    }

    private static void WriteFloat(ArrayBufferWriter<byte> writer, double value)
    {
        if (!double.IsFinite(value))
            throw new InvalidOperationException("Binary value floats must be finite.");

        WriteByte(writer, TagFloat);
        Span<byte> bytes = writer.GetSpan(sizeof(double));
        BinaryPrimitives.WriteDoubleLittleEndian(bytes, value);
        writer.Advance(sizeof(double));
    }

    private static void WriteArray(ArrayBufferWriter<byte> writer, IReadOnlyList<object> items, int depth)
    {
        WriteByte(writer, TagArray);
        WriteU32(writer, checked((uint)items.Count));
        foreach (object item in items)
            WriteValue(writer, item, depth + 1);
    }

    private static void WriteTable(ArrayBufferWriter<byte> writer, IReadOnlyDictionary<string, object> table, int depth)
    {
        WriteByte(writer, TagTable);
        WriteU32(writer, checked((uint)table.Count));
        // Keys sort by their UTF-8 bytes, as the Rust writer does. UTF-16 code-unit
        // order differs for a supplementary-plane character against U+E000..U+FFFF.
        var entries = new (byte[] Key, object Value)[table.Count];
        int index = 0;
        foreach ((string key, object value) in table)
            entries[index++] = (RuntimeReferenceGuards.StrictUtf8.GetBytes(key), value);
        Array.Sort(entries, static (left, right) => left.Key.AsSpan().SequenceCompareTo(right.Key));
        foreach ((byte[] key, object value) in entries)
        {
            WriteU32(writer, checked((uint)key.Length));
            writer.Write(key);
            WriteValue(writer, value, depth + 1);
        }
    }

    private static void WriteString(ArrayBufferWriter<byte> writer, string value)
    {
        int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(value);
        WriteU32(writer, checked((uint)byteCount));
        Span<byte> destination = writer.GetSpan(byteCount);
        int written = RuntimeReferenceGuards.StrictUtf8.GetBytes(value, destination);
        writer.Advance(written);
    }

    private static void WriteU16(ArrayBufferWriter<byte> writer, ushort value)
    {
        Span<byte> bytes = writer.GetSpan(sizeof(ushort));
        BinaryPrimitives.WriteUInt16LittleEndian(bytes, value);
        writer.Advance(sizeof(ushort));
    }

    private static void WriteU32(ArrayBufferWriter<byte> writer, uint value)
    {
        Span<byte> bytes = writer.GetSpan(sizeof(uint));
        BinaryPrimitives.WriteUInt32LittleEndian(bytes, value);
        writer.Advance(sizeof(uint));
    }

    private static void WriteByte(ArrayBufferWriter<byte> writer, byte value)
    {
        writer.GetSpan(1)[0] = value;
        writer.Advance(1);
    }

    private static void WriteBytes(ArrayBufferWriter<byte> writer, ReadOnlySpan<byte> value)
    {
        value.CopyTo(writer.GetSpan(value.Length));
        writer.Advance(value.Length);
    }
}
