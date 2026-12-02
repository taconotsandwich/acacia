using System.Buffers.Binary;
using System.ComponentModel;

namespace Acacia.Engine.Serialization;

/// <summary>
/// Reader for the binary <c>AVAL</c> value encoding of a .acaciadata payload, the byte-for-byte
/// counterpart of the Rust <c>acacia_binary::binary_value</c> codec.
/// </summary>
/// <remarks>
/// <para>
/// A payload is the 4-byte <c>AVAL</c> magic, a little-endian <c>u16</c> version, and exactly one
/// tagged root value (always a table). Every length and count is a little-endian <c>u32</c>; the
/// only <c>u16</c> is the version. Integers are <c>i64</c> and floats <c>f64</c>, both little-endian.
/// </para>
/// <para>
/// <see cref="Parse"/> produces a <c>(typeName, fields)</c> pair containing strings,
/// <see cref="long"/>, <see cref="double"/>, <see cref="bool"/>, <see cref="AvalDatetime"/>,
/// <see cref="List{T}"/>, and ordinal <see cref="Dictionary{TKey,TValue}"/>,
/// with the root <c>type</c> envelope extracted and validated.
/// </para>
/// <para>
/// Damaged input is an error, never wrong data: only known tags are read, nesting stops at
/// <see cref="MaxDepth"/> levels below the root, table keys must be strictly increasing in UTF-8
/// byte order (so no duplicates), and the root value must consume the whole payload.
/// </para>
/// </remarks>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class BinaryValueReader
{
    internal static ReadOnlySpan<byte> Magic => "AVAL"u8;
    internal const ushort Format = 1;

    /// <summary>Deepest nesting the reader follows, as Rust's <c>MAX_DEPTH</c>; the root is level 0.</summary>
    internal const int MaxDepth = 64;

    // Value tag bytes. Every encoded value is a single tag followed by its payload; the tags mirror
    // acacia_binary::binary_value one-for-one.
    internal const byte TagString = 0;
    internal const byte TagInteger = 1;
    internal const byte TagFloat = 2;
    internal const byte TagBoolean = 3;
    internal const byte TagDatetime = 4;
    internal const byte TagArray = 5;
    internal const byte TagTable = 6;

    // The string length bit a packed scene entry sets to index its string table instead, as
    // acacia_binary::binary_value::VALUE_REFERENCE_BIT.
    private const uint StringTableReferenceBit = 1u << 31;

    /// <summary>Whether <paramref name="payload"/> begins with the binary <c>AVAL</c> value magic.</summary>
    public static bool StartsWithMagic(ReadOnlySpan<byte> payload) => payload.StartsWith(Magic);

    /// <summary>
    /// Parses a binary <c>AVAL</c> payload into a type name and a (possibly nested) field dictionary,
    /// Throws <see cref="FormatException"/> on a bad magic,
    /// an unsupported version, an unknown value tag, a truncated payload, trailing bytes, a non-table
    /// root, or a missing/non-string <c>type</c> envelope.
    /// </summary>
    public static (string typeName, Dictionary<string, object> fields) Parse(ReadOnlySpan<byte> bytes)
    {
        var table = DecodeTable(bytes);

        // The root `type` key is the asset-type envelope; strip it so `fields` carries only bindable
        // data.
        if (!table.Remove("type", out var typeValue))
            throw new FormatException("Binary data asset is missing required 'type' key.");
        if (typeValue is not string typeName)
            throw new FormatException("Binary data asset 'type' must be a string.");
        RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));

        return (typeName, table);
    }

    internal static Dictionary<string, object> DecodeTable(ReadOnlySpan<byte> bytes)
    {
        return DecodeValue(bytes) as Dictionary<string, object>
            ?? throw new FormatException("Binary value root is not a table.");
    }

    internal static object DecodeValue(ReadOnlySpan<byte> bytes)
    {
        int pos = 0;
        ReadHeader(bytes, ref pos);

        var root = ReadValue(bytes, ref pos, 0);
        if (pos != bytes.Length)
            throw new FormatException($"Binary value: {bytes.Length - pos} trailing byte(s) after complete value.");

        return root;
    }

    private static void ReadHeader(ReadOnlySpan<byte> bytes, ref int pos)
    {
        if (!StartsWithMagic(bytes))
            throw new FormatException("Binary value: bad magic.");
        pos = Magic.Length;

        ushort version = ReadU16(bytes, ref pos);
        if (version != Format)
            throw new FormatException($"Binary value: unsupported version {version}; expected {Format}.");
    }

    private static object ReadValue(ReadOnlySpan<byte> bytes, ref int pos, int depth)
    {
        if (depth > MaxDepth)
            throw new FormatException($"Binary value: byte {pos}: value nesting exceeds the {MaxDepth} level limit.");

        byte tag = ReadByte(bytes, ref pos);
        return tag switch
        {
            TagString => ReadStr32(bytes, ref pos),
            TagInteger => ReadI64(bytes, ref pos),
            TagFloat => ReadF64(bytes, ref pos),
            TagBoolean => ReadBool(bytes, ref pos),
            TagDatetime => new AvalDatetime(ReadStr32(bytes, ref pos)),
            TagArray => ReadArray(bytes, ref pos, depth),
            TagTable => ReadTable(bytes, ref pos, depth),
            _ => throw new FormatException($"Binary value: unknown value tag {tag}."),
        };
    }

    private static List<object> ReadArray(ReadOnlySpan<byte> bytes, ref int pos, int depth)
    {
        uint count = ReadU32(bytes, ref pos);
        // Do not pre-size from the untrusted count; each recursive read is bounds-checked and fails
        // fast on a truncated buffer.
        var items = new List<object>();
        for (uint i = 0; i < count; i++)
            items.Add(ReadValue(bytes, ref pos, depth + 1));
        return items;
    }

    private static Dictionary<string, object> ReadTable(ReadOnlySpan<byte> bytes, ref int pos, int depth)
    {
        uint count = ReadU32(bytes, ref pos);
        var table = new Dictionary<string, object>(StringComparer.Ordinal);
        scoped ReadOnlySpan<byte> previous = default;
        for (uint i = 0; i < count; i++)
        {
            int keyPosition = pos;
            ReadOnlySpan<byte> keyBytes = ReadStr32Bytes(bytes, ref pos);
            string key = RuntimeReferenceGuards.GetUtf8String(keyBytes);
            if (i > 0 && keyBytes.SequenceCompareTo(previous) <= 0)
                throw new FormatException(
                    $"Binary value: byte {keyPosition}: table key '{key}' is a duplicate or not in UTF-8 order.");

            previous = keyBytes;
            table.Add(key, ReadValue(bytes, ref pos, depth + 1));
        }
        return table;
    }

    private static string ReadStr32(ReadOnlySpan<byte> bytes, ref int pos) =>
        RuntimeReferenceGuards.GetUtf8String(ReadStr32Bytes(bytes, ref pos));

    private static ReadOnlySpan<byte> ReadStr32Bytes(ReadOnlySpan<byte> bytes, ref int pos)
    {
        int lengthPosition = pos;
        uint length = ReadU32(bytes, ref pos);
        if ((length & StringTableReferenceBit) != 0)
            throw new FormatException(
                $"Binary value: byte {lengthPosition}: string table references are only valid inside packed scene entries.");
        if (length > (uint)(bytes.Length - pos))
            throw new FormatException("Binary value: string length exceeds buffer.");

        var slice = bytes.Slice(pos, (int)length);
        pos += (int)length;
        return slice;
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

/// <summary>
/// An <c>AVAL</c> datetime value: the text Rust stores for a TOML datetime, kept apart from a
/// string so it writes back under the datetime tag.
/// </summary>
internal readonly record struct AvalDatetime(string Text);
