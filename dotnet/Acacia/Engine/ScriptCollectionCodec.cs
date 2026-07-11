using System.Buffers.Binary;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine;

internal sealed class ScriptCollectionCodec<T>
{
    private const byte StringTag = 13;
    private const byte AssetRefTag = 17;
    private const byte NodeRefTag = 18;

    private readonly Func<Guid, T>? _resolveReference;
    private readonly Func<T, Guid>? _extractReference;
    private readonly int _fixedSize;

    private ScriptCollectionCodec(byte tag, int fixedSize)
    {
        Tag = tag;
        _fixedSize = fixedSize;
    }

    private ScriptCollectionCodec(byte tag, Func<Guid, T> resolveReference, Func<T, Guid> extractReference)
    {
        Tag = tag;
        _fixedSize = 16;
        _resolveReference = resolveReference;
        _extractReference = extractReference;
    }

    internal byte Tag { get; }

    internal bool IsString => Tag == StringTag;

    internal static ScriptCollectionCodec<T> CreateValue(byte tag)
    {
        if (tag == StringTag)
        {
            if (typeof(T) != typeof(string))
                throw new InvalidOperationException(
                    $"Dynamic collection tag {StringTag} requires System.String, not {typeof(T).FullName}.");
            return new ScriptCollectionCodec<T>(tag, fixedSize: 0);
        }

        int size = FixedSizeForTag(tag);
        if (tag is AssetRefTag or NodeRefTag)
            throw new InvalidOperationException(
                $"Reference collection tag {tag} requires a reference-specialized shim factory.");
        Type actualType = typeof(T).IsEnum ? Enum.GetUnderlyingType(typeof(T)) : typeof(T);
        Type expectedType = ClrTypeForTag(tag);
        if (actualType != expectedType)
            throw new InvalidOperationException(
                $"Dynamic collection tag {tag} requires {expectedType.FullName}, not {typeof(T).FullName}.");
        if (Unsafe.SizeOf<T>() != size)
            throw new InvalidOperationException(
                $"Dynamic collection tag {tag} has width {size}, but {typeof(T).FullName} has width {Unsafe.SizeOf<T>()}.");
        if (!BitConverter.IsLittleEndian)
            throw new PlatformNotSupportedException("Acacia dynamic collection scalars require a little-endian runtime.");
        return new ScriptCollectionCodec<T>(tag, size);
    }

    internal static ScriptCollectionCodec<T> CreateReference(
        byte tag,
        Func<Guid, T> resolveReference,
        Func<T, Guid> extractReference)
    {
        if (tag is not AssetRefTag and not NodeRefTag)
            throw new ArgumentOutOfRangeException(nameof(tag), tag, "Reference collections require tag 17 or 18.");
        return new ScriptCollectionCodec<T>(tag, resolveReference, extractReference);
    }

    internal byte[] Encode(T value)
    {
        if (_extractReference != null)
            return EncodeGuid(_extractReference(value));

        if (IsString)
            return EncodeString((string?)(object?)value);

        byte[] bytes = new byte[_fixedSize];
        Unsafe.WriteUnaligned(ref MemoryMarshal.GetArrayDataReference(bytes), value);
        return bytes;
    }

    internal T Decode(ReadOnlySpan<byte> bytes)
    {
        if (_resolveReference != null)
        {
            if (bytes.Length != 16)
                throw Malformed(bytes.Length, 16);
            return _resolveReference(DecodeGuid(bytes));
        }

        if (IsString)
            return (T)(object?)DecodeString(bytes)!;

        if (bytes.Length != _fixedSize)
            throw Malformed(bytes.Length, _fixedSize);
        return Unsafe.ReadUnaligned<T>(ref MemoryMarshal.GetReference(bytes));
    }

    private InvalidOperationException Malformed(int actual, int expected)
        => new($"Native dynamic collection element tag {Tag} returned {actual} bytes; expected {expected}.");

    private static int FixedSizeForTag(byte tag) => tag switch
    {
        0 or 1 or 6 => 4,
        2 or 12 or 14 => 1,
        3 or 4 or 7 => 8,
        5 or 15 or 16 => 2,
        8 => 8,
        9 => 12,
        10 or 11 => 16,
        AssetRefTag or NodeRefTag => 16,
        _ => throw new ArgumentOutOfRangeException(nameof(tag), tag, "Unsupported dynamic collection scalar tag."),
    };

    private static Type ClrTypeForTag(byte tag) => tag switch
    {
        0 => typeof(float),
        1 => typeof(int),
        2 => typeof(bool),
        3 => typeof(double),
        4 => typeof(long),
        5 => typeof(short),
        6 => typeof(uint),
        7 => typeof(ulong),
        8 => typeof(Vector2),
        9 => typeof(Vector3),
        10 => typeof(Vector4),
        11 => typeof(Quaternion),
        12 => typeof(byte),
        14 => typeof(sbyte),
        15 => typeof(ushort),
        16 => typeof(char),
        _ => throw new ArgumentOutOfRangeException(nameof(tag), tag, "Unsupported dynamic collection scalar tag."),
    };

    private static byte[] EncodeString(string? value)
    {
        if (value == null)
        {
            byte[] nullPayload = new byte[4];
            BinaryPrimitives.WriteInt32LittleEndian(nullPayload, -1);
            return nullPayload;
        }

        int byteCount = Encoding.UTF8.GetByteCount(value);
        byte[] payload = new byte[checked(4 + byteCount)];
        BinaryPrimitives.WriteInt32LittleEndian(payload, byteCount);
        Encoding.UTF8.GetBytes(value, payload.AsSpan(4));
        return payload;
    }

    private static string? DecodeString(ReadOnlySpan<byte> bytes)
    {
        if (bytes.Length < 4)
            throw new InvalidOperationException("Native dynamic collection string is missing its length prefix.");

        int length = BinaryPrimitives.ReadInt32LittleEndian(bytes);
        if (length == -1 && bytes.Length == 4)
            return null;
        if (length < 0 || bytes.Length != checked(4 + length))
            throw new InvalidOperationException("Native dynamic collection string has an invalid length prefix.");
        return Encoding.UTF8.GetString(bytes.Slice(4));
    }

    private static unsafe byte[] EncodeGuid(Guid value)
    {
        byte[] bytes = new byte[16];
        fixed (byte* pointer = bytes)
            UuidConvert.ToBigEndian(value, pointer);
        return bytes;
    }

    private static unsafe Guid DecodeGuid(ReadOnlySpan<byte> bytes)
    {
        fixed (byte* pointer = bytes)
            return UuidConvert.FromBigEndian(pointer);
    }
}

internal static class ScriptCollectionComparer
{
    internal static IEqualityComparer<T> Default<T>() => EqualityComparer<T>.Default;

    internal static void RequireSupported<T>(IEqualityComparer<T> comparer, string parameterName)
    {
        if (ReferenceEquals(comparer, EqualityComparer<T>.Default))
            return;
        if (typeof(T) == typeof(string) && ReferenceEquals(comparer, StringComparer.Ordinal))
            return;

        throw new NotSupportedException(
            $"{parameterName} uses a custom comparer. Woven collections support only the default comparer or StringComparer.Ordinal.");
    }
}
