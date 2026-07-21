using System.Buffers.Binary;
using System.ComponentModel;

namespace Acacia.Engine;

/// <summary>
/// Reader for the binary <c>AVAL</c> value encoding of a .acaciadata payload, the byte-for-byte
/// counterpart of the Rust <c>acacia_loader::binary_value</c> codec.
/// </summary>
/// <remarks>
/// <para>
/// A payload is the 4-byte <c>AVAL</c> magic, a little-endian <c>u16</c> version, and exactly one
/// tagged root value (always a table). Every length and count is a little-endian <c>u32</c>; the
/// only <c>u16</c> is the version. Integers are <c>i64</c> and floats <c>f64</c>, both little-endian.
/// </para>
/// <para>
/// <see cref="Parse"/> produces the same <c>(typeName, fields)</c> shape as
/// <see cref="TomlReader.Parse"/>: strings, <see cref="long"/>, <see cref="double"/>,
/// <see cref="bool"/>, <see cref="List{T}"/>, and ordinal <see cref="Dictionary{TKey,TValue}"/>,
/// with the root <c>type</c> envelope extracted and validated, so a baked binary asset and its TOML
/// source flow through the managed data loader identically.
/// </para>
/// </remarks>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class BinaryValueReader
{
    private static ReadOnlySpan<byte> Magic => "AVAL"u8;
    private const ushort FormatV1 = 1;

    // Value tag bytes. Every encoded value is a single tag followed by its payload; the tags mirror
    // acacia_loader::binary_value one-for-one.
    private const byte TagString = 0;
    private const byte TagInteger = 1;
    private const byte TagFloat = 2;
    private const byte TagBoolean = 3;
    private const byte TagDatetime = 4;
    private const byte TagArray = 5;
    private const byte TagTable = 6;

    /// <summary>Whether <paramref name="payload"/> begins with the binary <c>AVAL</c> value magic.</summary>
    public static bool StartsWithMagic(ReadOnlySpan<byte> payload) => payload.StartsWith(Magic);

    /// <summary>
    /// Parses a binary <c>AVAL</c> payload into a type name and a (possibly nested) field dictionary,
    /// mirroring <see cref="TomlReader.Parse"/>. Throws <see cref="FormatException"/> on a bad magic,
    /// an unsupported version, an unknown value tag, a truncated payload, trailing bytes, a non-table
    /// root, or a missing/non-string <c>type</c> envelope.
    /// </summary>
    public static (string typeName, Dictionary<string, object> fields) Parse(ReadOnlySpan<byte> bytes)
    {
        int pos = 0;
        ReadHeader(bytes, ref pos);

        var root = ReadValue(bytes, ref pos);
        if (pos != bytes.Length)
            throw new FormatException($"Binary value: {bytes.Length - pos} trailing byte(s) after complete value.");

        if (root is not Dictionary<string, object> table)
            throw new FormatException("Binary data asset root is not a table.");

        // The root `type` key is the asset-type envelope; strip it so `fields` carries only bindable
        // data, exactly as TomlReader.Parse omits the root type from its returned dictionary.
        if (!table.Remove("type", out var typeValue))
            throw new FormatException("Binary data asset is missing required 'type' key.");
        if (typeValue is not string typeName)
            throw new FormatException("Binary data asset 'type' must be a string.");
        RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));

        return (typeName, table);
    }

    private static void ReadHeader(ReadOnlySpan<byte> bytes, ref int pos)
    {
        if (!StartsWithMagic(bytes))
            throw new FormatException("Binary value: bad magic.");
        pos = Magic.Length;

        ushort version = ReadU16(bytes, ref pos);
        if (version != FormatV1)
            throw new FormatException($"Binary value: unsupported version {version}.");
    }

    private static object ReadValue(ReadOnlySpan<byte> bytes, ref int pos)
    {
        byte tag = ReadByte(bytes, ref pos);
        return tag switch
        {
            TagString => ReadStr32(bytes, ref pos),
            TagInteger => ReadI64(bytes, ref pos),
            TagFloat => ReadF64(bytes, ref pos),
            TagBoolean => ReadBool(bytes, ref pos),
            // Parity with TomlReader, whose object model has no datetime: data-asset fields are
            // scalars, arrays, and tables, never datetimes.
            TagDatetime => throw new FormatException("Binary value: datetime fields are not supported in data assets."),
            TagArray => ReadArray(bytes, ref pos),
            TagTable => ReadTable(bytes, ref pos),
            _ => throw new FormatException($"Binary value: unknown value tag {tag}."),
        };
    }

    private static List<object> ReadArray(ReadOnlySpan<byte> bytes, ref int pos)
    {
        uint count = ReadU32(bytes, ref pos);
        // Do not pre-size from the untrusted count; each recursive read is bounds-checked and fails
        // fast on a truncated buffer.
        var items = new List<object>();
        for (uint i = 0; i < count; i++)
            items.Add(ReadValue(bytes, ref pos));
        return items;
    }

    private static Dictionary<string, object> ReadTable(ReadOnlySpan<byte> bytes, ref int pos)
    {
        uint count = ReadU32(bytes, ref pos);
        var table = new Dictionary<string, object>(StringComparer.Ordinal);
        for (uint i = 0; i < count; i++)
        {
            string key = ReadStr32(bytes, ref pos);
            // Last write wins on a duplicate key, matching the codec's map insert.
            table[key] = ReadValue(bytes, ref pos);
        }
        return table;
    }

    private static string ReadStr32(ReadOnlySpan<byte> bytes, ref int pos)
    {
        uint length = ReadU32(bytes, ref pos);
        if (length > (uint)(bytes.Length - pos))
            throw new FormatException("Binary value: string length exceeds buffer.");

        var slice = bytes.Slice(pos, (int)length);
        pos += (int)length;
        return RuntimeReferenceGuards.GetUtf8String(slice);
    }

    private static bool ReadBool(ReadOnlySpan<byte> bytes, ref int pos)
    {
        byte value = ReadByte(bytes, ref pos);
        return value switch
        {
            0 => false,
            1 => true,
            _ => throw new FormatException($"Binary value: invalid boolean byte {value}."),
        };
    }

    private static ushort ReadU16(ReadOnlySpan<byte> bytes, ref int pos) =>
        BinaryPrimitives.ReadUInt16LittleEndian(Take(bytes, ref pos, 2));

    private static uint ReadU32(ReadOnlySpan<byte> bytes, ref int pos) =>
        BinaryPrimitives.ReadUInt32LittleEndian(Take(bytes, ref pos, 4));

    private static long ReadI64(ReadOnlySpan<byte> bytes, ref int pos) =>
        BinaryPrimitives.ReadInt64LittleEndian(Take(bytes, ref pos, 8));

    private static double ReadF64(ReadOnlySpan<byte> bytes, ref int pos) =>
        BinaryPrimitives.ReadDoubleLittleEndian(Take(bytes, ref pos, 8));

    private static byte ReadByte(ReadOnlySpan<byte> bytes, ref int pos)
    {
        if (pos >= bytes.Length)
            throw new FormatException("Binary value: unexpected end of buffer.");
        return bytes[pos++];
    }

    private static ReadOnlySpan<byte> Take(ReadOnlySpan<byte> bytes, ref int pos, int need)
    {
        if (need > bytes.Length - pos)
            throw new FormatException("Binary value: unexpected end of buffer.");

        var slice = bytes.Slice(pos, need);
        pos += need;
        return slice;
    }
}
