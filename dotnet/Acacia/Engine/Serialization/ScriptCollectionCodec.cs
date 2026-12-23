using System.Buffers.Binary;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Shared;

namespace Acacia.Engine.Serialization;

internal sealed partial class ScriptCollectionCodec<T>
{
    private const byte StringTag = ScriptFieldTagContract.String;
    private const byte AssetRefTag = ScriptFieldTagContract.AssetRef;
    private const byte NodeRefTag = ScriptFieldTagContract.WorldRef;
    private const byte AggregateTag = ScriptFieldTagContract.Aggregate;

    private readonly Func<Guid, T>? _resolveReference;
    private readonly Func<T, Guid>? _extractReference;
    private readonly Func<T, byte[]>? _encodeAggregate;
    private readonly Func<byte[], T>? _decodeAggregate;
    private readonly AcaciaReferenceValueEncoder<T>? _encodeReferenceAggregate;
    private readonly AcaciaReferenceAggregateDecoder<T>? _decodeReferenceAggregate;
    private readonly int _fixedSize;
    private readonly bool _requireResolvedHashReferences;
    private readonly bool _isReferenceRid;

    private ScriptCollectionCodec(byte tag, int fixedSize)
    {
        Tag = tag;
        _fixedSize = fixedSize;
    }

    private ScriptCollectionCodec(
        byte tag,
        Func<Guid, T> resolveReference,
        Func<T, Guid> extractReference,
        bool requireResolvedHashReferences
    )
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
        bool requireResolvedHashReferences
    )
    {
        Tag = AggregateTag;
        _encodeAggregate = encodeAggregate;
        _decodeAggregate = decodeAggregate;
        _requireResolvedHashReferences = requireResolvedHashReferences;
    }

    private ScriptCollectionCodec(
        AcaciaReferenceValueEncoder<T> encodeAggregate,
        AcaciaReferenceAggregateDecoder<T> decodeAggregate,
        bool requireResolvedHashReferences
    )
    {
        Tag = AggregateTag;
        _encodeReferenceAggregate = encodeAggregate;
        _decodeReferenceAggregate = decodeAggregate;
        _requireResolvedHashReferences = requireResolvedHashReferences;
    }

    private ScriptCollectionCodec(bool isReferenceRid)
    {
        Tag = ScriptReferenceWireEncoding.FixedTagReferenceRid;
        _fixedSize = sizeof(ulong);
        _isReferenceRid = isReferenceRid;
    }

    internal byte Tag { get; }

    internal bool IsString => Tag == StringTag;

    internal bool IsAggregate => Tag == AggregateTag;

    internal bool IsReference => _resolveReference != null;

    internal bool IsReferenceRid => _isReferenceRid;

    internal bool RequiresReferenceContext => _isReferenceRid || _encodeReferenceAggregate is not null;

    internal IEqualityComparer<T> Comparer =>
        _isReferenceRid ? new ReferenceIdentityComparer(null)
        : _encodeReferenceAggregate is not null
            ? new ReferenceAggregateWireComparer(_encodeReferenceAggregate, guard: null, _requireResolvedHashReferences)
        : _encodeAggregate == null ? EqualityComparer<T>.Default
        : new AggregateWireComparer(_encodeAggregate, null, _requireResolvedHashReferences);

    internal IEqualityComparer<T> CreateGuardedComparer(Action guard)
    {
        ArgumentNullException.ThrowIfNull(guard);
        return _isReferenceRid ? new ReferenceIdentityComparer(guard)
            : _encodeReferenceAggregate is not null
                ? new ReferenceAggregateWireComparer(_encodeReferenceAggregate, guard, _requireResolvedHashReferences)
            : _encodeAggregate == null ? EqualityComparer<T>.Default
            : new AggregateWireComparer(_encodeAggregate, guard, _requireResolvedHashReferences);
    }

    internal static ScriptCollectionCodec<T> CreateValue(byte tag)
    {
        if (tag == StringTag)
        {
            if (typeof(T) != typeof(string))
                throw new InvalidOperationException(
                    $"Dynamic collection tag {StringTag} requires System.String, not {typeof(T).FullName}."
                );
            return new ScriptCollectionCodec<T>(tag, fixedSize: 0);
        }

        int size = FixedSizeForTag(tag);
        if (tag is AssetRefTag or NodeRefTag)
            throw new InvalidOperationException(
                $"Reference collection tag {tag} requires a reference-specialized shim factory."
            );
        Type actualType =
            typeof(T).IsEnum ? Enum.GetUnderlyingType(typeof(T))
            : U32MaskFields.IsMaskType(typeof(T)) ? typeof(uint)
            : typeof(T);
        Type expectedType = ClrTypeForTag(tag);
        if (actualType != expectedType)
            throw new InvalidOperationException(
                $"Dynamic collection tag {tag} requires {expectedType.FullName}, not {typeof(T).FullName}."
            );
        if (Unsafe.SizeOf<T>() != size)
            throw new InvalidOperationException(
                $"Dynamic collection tag {tag} has width {size}, but {typeof(T).FullName} has width "
                    + $"{Unsafe.SizeOf<T>()}."
            );
        if (!BitConverter.IsLittleEndian)
            throw new PlatformNotSupportedException(
                "Acacia dynamic collection scalars require a little-endian runtime."
            );
        return new ScriptCollectionCodec<T>(tag, size);
    }

    internal static ScriptCollectionCodec<T> CreateReference(
        byte tag,
        Func<Guid, T> resolveReference,
        Func<T, Guid> extractReference,
        bool requireResolvedHashReferences = false
    )
    {
        if (tag is not AssetRefTag and not NodeRefTag)
            throw new ArgumentOutOfRangeException(nameof(tag), tag, "Reference collections require tag 17 or 18.");
        return new ScriptCollectionCodec<T>(tag, resolveReference, extractReference, requireResolvedHashReferences);
    }

    internal static ScriptCollectionCodec<T> CreateAggregate(
        Func<T, byte[]> encodeAggregate,
        Func<byte[], T> decodeAggregate,
        bool requireResolvedHashReferences = false
    )
    {
        ArgumentNullException.ThrowIfNull(encodeAggregate);
        ArgumentNullException.ThrowIfNull(decodeAggregate);
        RequireAggregateType();
        return new ScriptCollectionCodec<T>(encodeAggregate, decodeAggregate, requireResolvedHashReferences);
    }

    internal static ScriptCollectionCodec<T> CreateReferenceAggregate(
        AcaciaReferenceValueEncoder<T> encodeAggregate,
        AcaciaReferenceAggregateDecoder<T> decodeAggregate,
        bool requireResolvedHashReferences = false
    )
    {
        ArgumentNullException.ThrowIfNull(encodeAggregate);
        ArgumentNullException.ThrowIfNull(decodeAggregate);
        RequireAggregateType();
        return new ScriptCollectionCodec<T>(encodeAggregate, decodeAggregate, requireResolvedHashReferences);
    }

    internal static ScriptCollectionCodec<T> CreateReferenceRid()
    {
        if (typeof(T).IsValueType)
        {
            throw new InvalidOperationException(
                $"Serialized RID collections require a reference contract type, not {typeof(T).FullName}."
            );
        }
        return new ScriptCollectionCodec<T>(isReferenceRid: true);
    }

    internal byte[] Encode(T value)
    {
        if (RequiresReferenceContext)
        {
            throw new InvalidOperationException(
                "RID-bearing collection values require a reference-owner mutation context."
            );
        }
        if (_encodeAggregate != null)
            return EncodeAggregateValue(value);

        if (_extractReference != null)
        {
            return EncodeGuid(ExtractReference(value));
        }

        if (IsString)
            return EncodeString((string?)(object?)value);

        byte[] bytes = new byte[_fixedSize];
        Unsafe.WriteUnaligned(ref MemoryMarshal.GetArrayDataReference(bytes), value);
        return bytes;
    }

    internal T Decode(ReadOnlySpan<byte> bytes)
    {
        if (RequiresReferenceContext)
        {
            throw new InvalidOperationException(
                "RID-bearing collection values require a reference-owner resolution context."
            );
        }
        if (_decodeAggregate != null)
            return DecodeAggregateValue(bytes);

        if (_resolveReference != null)
        {
            if (bytes.Length != 16)
                throw Malformed(bytes.Length, 16);
            return ResolveReference(DecodeGuid(bytes));
        }

        if (IsString)
            return (T)(object?)DecodeString(bytes)!;

        if (bytes.Length != _fixedSize)
            throw Malformed(bytes.Length, _fixedSize);
        return Unsafe.ReadUnaligned<T>(ref MemoryMarshal.GetReference(bytes));
    }

    internal T Decode(ReadOnlySpan<byte> bytes, AcaciaReferenceValueResolver resolver)
    {
        ArgumentNullException.ThrowIfNull(resolver);
        if (_decodeReferenceAggregate is null)
        {
            throw new InvalidOperationException(
                $"Collection codec for {typeof(T).FullName} is not a RID-bearing aggregate codec."
            );
        }
        byte[] payload = ValidateAggregatePayload(bytes.ToArray());
        return _requireResolvedHashReferences
            ? AcaciaScript.WithHashReferenceScope(() => _decodeReferenceAggregate(payload, resolver))
            : _decodeReferenceAggregate(payload, resolver);
    }

    internal int GetStandaloneLength(ReadOnlySpan<byte> bytes)
    {
        if (_isReferenceRid)
        {
            RequireAvailable(bytes, sizeof(ulong));
            ulong referenceId = BinaryPrimitives.ReadUInt64LittleEndian(bytes);
            if (referenceId > ReferenceAttachment.MaxReferenceId)
            {
                throw new InvalidOperationException(
                    $"A serialized RID collection element contains invalid RID {referenceId}."
                );
            }
            return sizeof(ulong);
        }

        if (IsString || IsAggregate)
        {
            RequireAvailable(bytes, sizeof(int));
            int bodyLength = BinaryPrimitives.ReadInt32LittleEndian(bytes);
            if (IsString && bodyLength == -1)
                return sizeof(int);
            if (bodyLength < 0)
            {
                throw new InvalidOperationException(
                    $"Dynamic collection element tag {Tag} has invalid body length {bodyLength}."
                );
            }
            int totalLength = checked(sizeof(int) + bodyLength);
            RequireAvailable(bytes, totalLength);
            if (IsString)
            {
                try
                {
                    _ = RuntimeReferenceGuards.StrictUtf8.GetCharCount(bytes.Slice(sizeof(int), bodyLength));
                }
                catch (DecoderFallbackException error)
                {
                    throw new InvalidOperationException("Dynamic collection string is not valid UTF-8.", error);
                }
            }
            return totalLength;
        }

        RequireAvailable(bytes, _fixedSize);
        return _fixedSize;
    }

    internal void WriteDetachedValue(AcaciaReferenceValueWriter writer, T value)
    {
        ArgumentNullException.ThrowIfNull(writer);
        if (_isReferenceRid)
        {
            writer.WriteReference(value);
            return;
        }
        if (_encodeReferenceAggregate is not null)
        {
            if (_requireResolvedHashReferences)
            {
                _ = AcaciaScript.WithHashReferenceScope(() =>
                {
                    _encodeReferenceAggregate(writer, value);
                    return true;
                });
            }
            else
            {
                _encodeReferenceAggregate(writer, value);
            }
            return;
        }
        writer.WriteSerializedBytes(Encode(value));
    }

    internal byte[] EncodeDetachedValue(AcaciaReferenceValueWriter owner, T value)
    {
        ArgumentNullException.ThrowIfNull(owner);
        AcaciaReferenceValueWriter nested = owner.CreateNested();
        WriteDetachedValue(nested, value);
        return nested.Finish();
    }

    internal bool WireEquals(ReadOnlySpan<byte> left, ReadOnlySpan<byte> right)
    {
        if (_isReferenceRid || IsAggregate || Tag is AssetRefTag or NodeRefTag)
            return left.SequenceEqual(right);
        if (Tag == 2)
        {
            return left.Length == 1 && right.Length == 1 && (left[0] != 0) == (right[0] != 0);
        }
        if (Tag == 0)
        {
            return left.Length == sizeof(float)
                && right.Length == sizeof(float)
                && CanonicalSingleBits(left) == CanonicalSingleBits(right);
        }
        if (Tag == 3)
        {
            return left.Length == sizeof(double)
                && right.Length == sizeof(double)
                && CanonicalDoubleBits(left) == CanonicalDoubleBits(right);
        }
        if (Tag is 8 or 9 or 10 or 11)
        {
            if (left.Length != right.Length || left.Length % sizeof(float) != 0)
                return false;
            for (int offset = 0; offset < left.Length; offset += sizeof(float))
            {
                if (
                    CanonicalSingleBits(left.Slice(offset, sizeof(float)))
                    != CanonicalSingleBits(right.Slice(offset, sizeof(float)))
                )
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
                $"Dynamic collection element is truncated: {bytes.Length} bytes remain, but {required} are required."
            );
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
                "A dead node or component cannot be encoded in a hash-role collection."
            );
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
                "An unresolved node or component identity cannot be materialized from a hash-role collection."
            );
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
                $"Dynamic collection aggregate tag {AggregateTag} requires a non-enum struct, not {typeof(T).FullName}."
            );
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
                $"A dynamic aggregate element declared body length {bodyLength} but supplied "
                    + $"{bytes.Length - sizeof(int)} bytes."
            );
        }
        return bytes;
    }

    private InvalidOperationException Malformed(int actual, int expected) =>
        new($"Native dynamic collection element tag {Tag} returned {actual} bytes; expected {expected}.");

    internal static int FixedSizeForTag(byte tag) =>
        ScriptReferenceWireEncoding.TryGetFixedWidth(tag, out int width)
            ? width
            : throw new ArgumentOutOfRangeException(nameof(tag), tag, "Unsupported dynamic collection scalar tag.");

    private static Type ClrTypeForTag(byte tag) =>
        tag switch
        {
            ScriptFieldTagContract.F32 => typeof(float),
            ScriptFieldTagContract.I32 => typeof(int),
            ScriptFieldTagContract.Bool => typeof(bool),
            ScriptFieldTagContract.F64 => typeof(double),
            ScriptFieldTagContract.I64 => typeof(long),
            ScriptFieldTagContract.I16 => typeof(short),
            ScriptFieldTagContract.U32 => typeof(uint),
            ScriptFieldTagContract.U64 => typeof(ulong),
            ScriptFieldTagContract.Vector2 => typeof(Vector2),
            ScriptFieldTagContract.Vector3 => typeof(Vector3),
            ScriptFieldTagContract.Vector4 => typeof(Vector4),
            ScriptFieldTagContract.Quaternion => typeof(Quaternion),
            ScriptFieldTagContract.U8 => typeof(byte),
            ScriptFieldTagContract.I8 => typeof(sbyte),
            ScriptFieldTagContract.U16 => typeof(ushort),
            ScriptFieldTagContract.Char => typeof(char),
            _ => throw new ArgumentOutOfRangeException(nameof(tag), tag, "Unsupported dynamic collection scalar tag."),
        };

    private static byte[] EncodeString(string? value)
    {
        try
        {
            return ScriptReferenceWireEncoding.EncodeNullableString(value);
        }
        catch (EncoderFallbackException exception)
        {
            throw new InvalidOperationException(
                "Dynamic collection strings must contain valid Unicode scalar values.",
                exception
            );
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
            throw new InvalidOperationException("Native dynamic collection string is not valid UTF-8.", exception);
        }
    }

    private static byte[] EncodeGuid(Guid value)
    {
        byte[] bytes = new byte[16];
        UuidConvert.ToBigEndian(value, bytes);
        return bytes;
    }

    private static Guid DecodeGuid(ReadOnlySpan<byte> bytes) => UuidConvert.FromBigEndian(bytes);

    private sealed class AggregateWireComparer : IEqualityComparer<T>, IScriptCollectionWireComparer
    {
        private const ulong FnvOffset = 0xcbf29ce484222325;
        private const ulong FnvPrime = 0x100000001b3;
        private readonly Func<T, byte[]> _encode;
        private readonly Action? _guard;
        private readonly bool _requireResolvedHashReferences;

        internal AggregateWireComparer(Func<T, byte[]> encode, Action? guard, bool requireResolvedHashReferences)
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

    private sealed class ReferenceAggregateWireComparer : IEqualityComparer<T>, IScriptCollectionWireComparer
    {
        private readonly AcaciaReferenceValueEncoder<T> _encode;
        private readonly Action? _guard;
        private readonly bool _requireResolvedHashReferences;

        internal ReferenceAggregateWireComparer(
            AcaciaReferenceValueEncoder<T> encode,
            Action? guard,
            bool requireResolvedHashReferences
        )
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
                ? AcaciaScript.WithHashReferenceScope(() => AcaciaReferenceValueWriter.Canonicalize(value, _encode))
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
            return leftAttachment.EntityBits == rightAttachment.EntityBits
                && leftAttachment.TableOwnerId == rightAttachment.TableOwnerId
                && leftAttachment.ReferenceId == rightAttachment.ReferenceId;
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
                : HashCode.Combine(attachment.EntityBits, attachment.TableOwnerId, attachment.ReferenceId);
        }

        private static IAcaciaReferenceObject? RequireReference(T? value)
        {
            if (value is null)
                return null;
            if (ScriptReferenceRuntime.StoredReferenceIdentity(value) is IAcaciaReferenceObject reference)
                return reference;
            throw new InvalidOperationException(
                "A serialized reference value was not processed by the Acacia reference weaver."
            );
        }

        private static ReferenceAttachment RequireUsable(IAcaciaReferenceObject reference)
        {
            ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
            if (attachment.IsCollected)
            {
                throw new InvalidOperationException(
                    $"Collected RID {attachment.ReferenceId} cannot participate in a serialized reference set."
                );
            }
            return attachment;
        }
    }
}
