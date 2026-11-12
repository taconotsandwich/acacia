using System.Buffers.Binary;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Text;

namespace Acacia.Engine.Serialization;

internal sealed partial class ScriptCollectionCodec<T>
{

    internal bool WireEquals(ReadOnlySpan<byte> left, ReadOnlySpan<byte> right)
    {
        if (_isReferenceRid || IsAggregate || Tag is AssetRefTag or NodeRefTag)
            return left.SequenceEqual(right);
        if (Tag == 2)
        {
            return left.Length == 1 &&
                   right.Length == 1 &&
                   (left[0] != 0) == (right[0] != 0);
        }
        if (Tag == 0)
        {
            return left.Length == sizeof(float) &&
                   right.Length == sizeof(float) &&
                   CanonicalSingleBits(left) == CanonicalSingleBits(right);
        }
        if (Tag == 3)
        {
            return left.Length == sizeof(double) &&
                   right.Length == sizeof(double) &&
                   CanonicalDoubleBits(left) == CanonicalDoubleBits(right);
        }
        if (Tag is 8 or 9 or 10 or 11)
        {
            if (left.Length != right.Length || left.Length % sizeof(float) != 0)
                return false;
            for (int offset = 0; offset < left.Length; offset += sizeof(float))
            {
                if (CanonicalSingleBits(left.Slice(offset, sizeof(float))) !=
                    CanonicalSingleBits(right.Slice(offset, sizeof(float))))
                {
                    return false;
                }
            }
            return true;
        }
        if (IsString)
            return EqualityComparer<T>.Default.Equals(Decode(left), Decode(right));
        return left.SequenceEqual(right);
    }

    private static uint CanonicalSingleBits(ReadOnlySpan<byte> bytes)
    {
        uint bits = BinaryPrimitives.ReadUInt32LittleEndian(bytes);
        float value = BitConverter.Int32BitsToSingle(unchecked((int)bits));
        if (value == 0f)
            return 0;
        return float.IsNaN(value) ? unchecked((uint)BitConverter.SingleToInt32Bits(float.NaN)) : bits;
    }

    private static ulong CanonicalDoubleBits(ReadOnlySpan<byte> bytes)
    {
        ulong bits = BinaryPrimitives.ReadUInt64LittleEndian(bytes);
        double value = BitConverter.Int64BitsToDouble(unchecked((long)bits));
        if (value == 0d)
            return 0;
        return double.IsNaN(value) ? unchecked((ulong)BitConverter.DoubleToInt64Bits(double.NaN)) : bits;
    }

    private static void RequireAvailable(ReadOnlySpan<byte> bytes, int required)
    {
        if (bytes.Length < required)
        {
            throw new InvalidOperationException(
                $"Dynamic collection element is truncated: {bytes.Length} bytes remain, but {required} are required.");
        }
    }

    internal Guid ExtractReference(T value)
    {
        if (_extractReference == null)
            throw new InvalidOperationException($"Collection codec for {typeof(T).FullName} is not a reference codec.");
        Guid id = _extractReference(value);
        if (_requireResolvedHashReferences && id == Guid.Empty && value is not null)
        {
            throw new InvalidOperationException(
                "A dead node or component cannot be encoded in a hash-role collection.");
        }
        return id;
    }

    internal T ResolveReference(Guid id)
    {
        if (_resolveReference == null)
            throw new InvalidOperationException($"Collection codec for {typeof(T).FullName} is not a reference codec.");
        T resolved = _resolveReference(id);
        if (_requireResolvedHashReferences && id != Guid.Empty && resolved is null)
        {
            throw new InvalidOperationException(
                "An unresolved node or component identity cannot be materialized from a hash-role collection.");
        }
        return resolved;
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
            int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(value);
            byte[] payload = new byte[checked(4 + byteCount)];
            BinaryPrimitives.WriteInt32LittleEndian(payload, byteCount);
            RuntimeReferenceGuards.StrictUtf8.GetBytes(value, payload.AsSpan(4));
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
            return RuntimeReferenceGuards.StrictUtf8.GetString(bytes.Slice(4));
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

    private sealed class ReferenceAggregateWireComparer :
        IEqualityComparer<T>,
        IScriptCollectionWireComparer
    {
        private readonly AcaciaReferenceValueEncoder<T> _encode;
        private readonly Action? _guard;
        private readonly bool _requireResolvedHashReferences;

        internal ReferenceAggregateWireComparer(
            AcaciaReferenceValueEncoder<T> encode,
            Action? guard,
            bool requireResolvedHashReferences)
        {
            _encode = encode;
            _guard = guard;
            _requireResolvedHashReferences = requireResolvedHashReferences;
        }

        public bool Equals(T? left, T? right)
        {
            _guard?.Invoke();
            return Canonicalize(left!).Equals(Canonicalize(right!));
        }

        public int GetHashCode(T value)
        {
            _guard?.Invoke();
            return Canonicalize(value).GetHashCode();
        }

        private ScriptReferenceCanonicalValue Canonicalize(T value) =>
            _requireResolvedHashReferences
                ? AcaciaScript.WithHashReferenceScope(() =>
                    AcaciaReferenceValueWriter.Canonicalize(value, _encode))
                : AcaciaReferenceValueWriter.Canonicalize(value, _encode);
    }

    private sealed class ReferenceIdentityComparer : IEqualityComparer<T>, IScriptCollectionWireComparer
    {
        private readonly Action? _guard;

        internal ReferenceIdentityComparer(Action? guard) => _guard = guard;

        public bool Equals(T? left, T? right)
        {
            _guard?.Invoke();
            IAcaciaReferenceObject? leftReference = RequireReference(left);
            IAcaciaReferenceObject? rightReference = RequireReference(right);
            if (leftReference is null || rightReference is null)
                return leftReference is null && rightReference is null;

            ReferenceAttachment leftAttachment = RequireUsable(leftReference);
            ReferenceAttachment rightAttachment = RequireUsable(rightReference);
            if (leftAttachment.IsDetached || rightAttachment.IsDetached)
                return ReferenceEquals(leftReference, rightReference);
            return leftAttachment.EntityBits == rightAttachment.EntityBits &&
                   leftAttachment.TableOwnerId == rightAttachment.TableOwnerId &&
                   leftAttachment.ReferenceId == rightAttachment.ReferenceId;
        }

        public int GetHashCode(T value)
        {
            _guard?.Invoke();
            IAcaciaReferenceObject? reference = RequireReference(value);
            if (reference is null)
                return 0;
            ReferenceAttachment attachment = RequireUsable(reference);
            return attachment.IsDetached
                ? RuntimeHelpers.GetHashCode(reference)
                : HashCode.Combine(
                    attachment.EntityBits,
                    attachment.TableOwnerId,
                    attachment.ReferenceId);
        }

        private static IAcaciaReferenceObject? RequireReference(T? value)
        {
            if (value is null)
                return null;
            if (value is IAcaciaReferenceObject reference)
                return reference;
            throw new InvalidOperationException(
                "A serialized reference value was not processed by the Acacia reference weaver.");
        }

        private static ReferenceAttachment RequireUsable(IAcaciaReferenceObject reference)
        {
            ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
            if (attachment.IsCollected)
            {
                throw new InvalidOperationException(
                    $"Collected RID {attachment.ReferenceId} cannot participate in a serialized reference set.");
            }
            return attachment;
        }
    }
}
