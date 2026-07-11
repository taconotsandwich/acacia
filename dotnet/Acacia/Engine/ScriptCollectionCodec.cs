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
    private const byte AggregateTag = 19;
    private static readonly UTF8Encoding StrictUtf8 = new(false, true);

    private readonly Func<Guid, T>? _resolveReference;
    private readonly Func<T, Guid>? _extractReference;
    private readonly Func<T, byte[]>? _encodeAggregate;
    private readonly Func<byte[], T>? _decodeAggregate;
    private readonly int _fixedSize;
    private readonly bool _requireResolvedHashReferences;

    private ScriptCollectionCodec(byte tag, int fixedSize)
    {
        Tag = tag;
        _fixedSize = fixedSize;
    }

    private ScriptCollectionCodec(
        byte tag,
        Func<Guid, T> resolveReference,
        Func<T, Guid> extractReference,
        bool requireResolvedHashReferences)
    {
        Tag = tag;
        _fixedSize = 16;
        _resolveReference = resolveReference;
        _extractReference = extractReference;
        _requireResolvedHashReferences = requireResolvedHashReferences;
    }

    private ScriptCollectionCodec(
        Func<T, byte[]> encodeAggregate,
        Func<byte[], T> decodeAggregate,
        bool requireResolvedHashReferences)
    {
        Tag = AggregateTag;
        _encodeAggregate = encodeAggregate;
        _decodeAggregate = decodeAggregate;
        _requireResolvedHashReferences = requireResolvedHashReferences;
    }

    internal byte Tag { get; }

    internal bool IsString => Tag == StringTag;

    internal bool IsAggregate => Tag == AggregateTag;

    internal IEqualityComparer<T> Comparer => _encodeAggregate == null
        ? EqualityComparer<T>.Default
        : new AggregateWireComparer(_encodeAggregate, null, _requireResolvedHashReferences);

    internal IEqualityComparer<T> CreateGuardedComparer(Action guard)
    {
        ArgumentNullException.ThrowIfNull(guard);
        return _encodeAggregate == null
            ? EqualityComparer<T>.Default
            : new AggregateWireComparer(_encodeAggregate, guard, _requireResolvedHashReferences);
    }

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
        Func<T, Guid> extractReference,
        bool requireResolvedHashReferences = false)
    {
        if (tag is not AssetRefTag and not NodeRefTag)
            throw new ArgumentOutOfRangeException(nameof(tag), tag, "Reference collections require tag 17 or 18.");
        return new ScriptCollectionCodec<T>(
            tag,
            resolveReference,
            extractReference,
            requireResolvedHashReferences);
    }

    internal static ScriptCollectionCodec<T> CreateAggregate(
        Func<T, byte[]> encodeAggregate,
        Func<byte[], T> decodeAggregate,
        bool requireResolvedHashReferences = false)
    {
        ArgumentNullException.ThrowIfNull(encodeAggregate);
        ArgumentNullException.ThrowIfNull(decodeAggregate);
        RequireAggregateType();
        return new ScriptCollectionCodec<T>(
            encodeAggregate,
            decodeAggregate,
            requireResolvedHashReferences);
    }

    internal byte[] Encode(T value)
    {
        if (_encodeAggregate != null)
            return EncodeAggregateValue(value);

        if (_extractReference != null)
        {
            Guid id = _extractReference(value);
            if (_requireResolvedHashReferences && id == Guid.Empty && value is not null)
            {
                throw new InvalidOperationException(
                    "A dead node or component cannot be encoded in a hash-role collection.");
            }
            return EncodeGuid(id);
        }

        if (IsString)
            return EncodeString((string?)(object?)value);

        byte[] bytes = new byte[_fixedSize];
        Unsafe.WriteUnaligned(ref MemoryMarshal.GetArrayDataReference(bytes), value);
        return bytes;
    }

    internal T Decode(ReadOnlySpan<byte> bytes)
    {
        if (_decodeAggregate != null)
            return DecodeAggregateValue(bytes);

        if (_resolveReference != null)
        {
            if (bytes.Length != 16)
                throw Malformed(bytes.Length, 16);
            Guid id = DecodeGuid(bytes);
            T resolved = _resolveReference(id);
            if (_requireResolvedHashReferences && id != Guid.Empty && resolved is null)
            {
                throw new InvalidOperationException(
                    "An unresolved node or component identity cannot be materialized from a hash-role collection.");
            }
            return resolved;
        }

        if (IsString)
            return (T)(object?)DecodeString(bytes)!;

        if (bytes.Length != _fixedSize)
            throw Malformed(bytes.Length, _fixedSize);
        return Unsafe.ReadUnaligned<T>(ref MemoryMarshal.GetReference(bytes));
    }

    internal static byte[] EncodeAggregate(T value, Func<T, byte[]> encodeAggregate)
    {
        ArgumentNullException.ThrowIfNull(encodeAggregate);
        RequireAggregateType();
        return ValidateAggregatePayload(encodeAggregate(value));
    }

    internal static T DecodeAggregate(byte[] bytes, Func<byte[], T> decodeAggregate)
    {
        ArgumentNullException.ThrowIfNull(decodeAggregate);
        RequireAggregateType();
        return decodeAggregate(ValidateAggregatePayload(bytes));
    }

    private static void RequireAggregateType()
    {
        if (!typeof(T).IsValueType || typeof(T).IsEnum)
        {
            throw new InvalidOperationException(
                $"Dynamic collection aggregate tag {AggregateTag} requires a non-enum struct, not {typeof(T).FullName}.");
        }
    }

    private byte[] EncodeAggregateValue(T value)
    {
        byte[] payload = _requireResolvedHashReferences
            ? AcaciaScript.WithHashReferenceScope(() => _encodeAggregate!(value))
            : _encodeAggregate!(value);
        return ValidateAggregatePayload(payload);
    }

    private T DecodeAggregateValue(ReadOnlySpan<byte> bytes)
    {
        byte[] payload = ValidateAggregatePayload(bytes.ToArray());
        return _requireResolvedHashReferences
            ? AcaciaScript.WithHashReferenceScope(() => _decodeAggregate!(payload))
            : _decodeAggregate!(payload);
    }

    private static byte[] ValidateAggregatePayload(byte[] bytes)
    {
        if (bytes == null || bytes.Length < sizeof(int))
            throw new InvalidOperationException("A dynamic aggregate element is missing its body-length prefix.");
        int bodyLength = BinaryPrimitives.ReadInt32LittleEndian(bytes);
        if (bodyLength < 0 || bodyLength != bytes.Length - sizeof(int))
        {
            throw new InvalidOperationException(
                $"A dynamic aggregate element declared body length {bodyLength} but supplied {bytes.Length - sizeof(int)} bytes.");
        }
        return bytes;
    }

    private InvalidOperationException Malformed(int actual, int expected)
        => new($"Native dynamic collection element tag {Tag} returned {actual} bytes; expected {expected}.");

    internal static int FixedSizeForTag(byte tag) => tag switch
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

        try
        {
            int byteCount = StrictUtf8.GetByteCount(value);
            byte[] payload = new byte[checked(4 + byteCount)];
            BinaryPrimitives.WriteInt32LittleEndian(payload, byteCount);
            StrictUtf8.GetBytes(value, payload.AsSpan(4));
            return payload;
        }
        catch (EncoderFallbackException exception)
        {
            throw new InvalidOperationException(
                "Dynamic collection strings must contain valid Unicode scalar values.", exception);
        }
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
        try
        {
            return StrictUtf8.GetString(bytes.Slice(4));
        }
        catch (DecoderFallbackException exception)
        {
            throw new InvalidOperationException(
                "Native dynamic collection string is not valid UTF-8.", exception);
        }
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

    private sealed class AggregateWireComparer : IEqualityComparer<T>, IScriptCollectionWireComparer
    {
        private const ulong FnvOffset = 0xcbf29ce484222325;
        private const ulong FnvPrime = 0x100000001b3;
        private readonly Func<T, byte[]> _encode;
        private readonly Action? _guard;
        private readonly bool _requireResolvedHashReferences;

        internal AggregateWireComparer(
            Func<T, byte[]> encode,
            Action? guard,
            bool requireResolvedHashReferences)
        {
            _encode = encode;
            _guard = guard;
            _requireResolvedHashReferences = requireResolvedHashReferences;
        }

        public bool Equals(T? x, T? y)
        {
            _guard?.Invoke();
            byte[] left = Encode(x!);
            byte[] right = Encode(y!);
            return left.AsSpan().SequenceEqual(right);
        }

        public int GetHashCode(T value)
        {
            _guard?.Invoke();
            byte[] bytes = Encode(value);
            ulong hash = FnvOffset;
            hash = (hash ^ AggregateTag) * FnvPrime;
            foreach (byte valueByte in bytes)
                hash = (hash ^ valueByte) * FnvPrime;
            return unchecked((int)(hash ^ (hash >> 32)));
        }

        private byte[] Encode(T value)
        {
            byte[] payload = _requireResolvedHashReferences
                ? AcaciaScript.WithHashReferenceScope(() => _encode(value))
                : _encode(value);
            return ValidateAggregatePayload(payload);
        }
    }
}

internal interface IScriptCollectionWireComparer { }

internal static class ScriptCollectionComparer
{
    internal static IEqualityComparer<T> Default<T>() => EqualityComparer<T>.Default;

    internal static void RequireSupported<T>(IEqualityComparer<T> comparer, string parameterName)
    {
        if (ReferenceEquals(comparer, EqualityComparer<T>.Default))
            return;
        if (comparer is IScriptCollectionWireComparer)
            return;
        if (typeof(T) == typeof(string) && ReferenceEquals(comparer, StringComparer.Ordinal))
            return;

        throw new NotSupportedException(
            $"{parameterName} uses a custom comparer. Woven collections support only the default comparer or StringComparer.Ordinal.");
    }
}
