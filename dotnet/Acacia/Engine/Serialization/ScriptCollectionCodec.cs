using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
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

    private ScriptCollectionCodec(
        AcaciaReferenceValueEncoder<T> encodeAggregate,
        AcaciaReferenceAggregateDecoder<T> decodeAggregate,
        bool requireResolvedHashReferences)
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

    internal bool RequiresReferenceContext =>
        _isReferenceRid || _encodeReferenceAggregate is not null;

    internal IEqualityComparer<T> Comparer => _isReferenceRid
        ? new ReferenceIdentityComparer(null)
        : _encodeReferenceAggregate is not null
            ? new ReferenceAggregateWireComparer(
                _encodeReferenceAggregate,
                guard: null,
                _requireResolvedHashReferences)
        : _encodeAggregate == null
            ? EqualityComparer<T>.Default
            : new AggregateWireComparer(_encodeAggregate, null, _requireResolvedHashReferences);

    internal IEqualityComparer<T> CreateGuardedComparer(Action guard)
    {
        ArgumentNullException.ThrowIfNull(guard);
        return _isReferenceRid
            ? new ReferenceIdentityComparer(guard)
            : _encodeReferenceAggregate is not null
                ? new ReferenceAggregateWireComparer(
                    _encodeReferenceAggregate,
                    guard,
                    _requireResolvedHashReferences)
            : _encodeAggregate == null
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

    internal static ScriptCollectionCodec<T> CreateReferenceAggregate(
        AcaciaReferenceValueEncoder<T> encodeAggregate,
        AcaciaReferenceAggregateDecoder<T> decodeAggregate,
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

    internal static ScriptCollectionCodec<T> CreateReferenceRid()
    {
        if (typeof(T).IsValueType)
        {
            throw new InvalidOperationException(
                $"Serialized RID collections require a reference contract type, not {typeof(T).FullName}.");
        }
        return new ScriptCollectionCodec<T>(isReferenceRid: true);
    }

    internal byte[] Encode(T value)
    {
        if (RequiresReferenceContext)
        {
            throw new InvalidOperationException(
                "RID-bearing collection values require a reference-owner mutation context.");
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
                "RID-bearing collection values require a reference-owner resolution context.");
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

    internal T Decode(
        ReadOnlySpan<byte> bytes,
        AcaciaReferenceValueResolver resolver)
    {
        ArgumentNullException.ThrowIfNull(resolver);
        if (_decodeReferenceAggregate is null)
        {
            throw new InvalidOperationException(
                $"Collection codec for {typeof(T).FullName} is not a RID-bearing aggregate codec.");
        }
        byte[] payload = ValidateAggregatePayload(bytes.ToArray());
        return _requireResolvedHashReferences
            ? AcaciaScript.WithHashReferenceScope(() =>
                _decodeReferenceAggregate(payload, resolver))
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
                    $"A serialized RID collection element contains invalid RID {referenceId}.");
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
                    $"Dynamic collection element tag {Tag} has invalid body length {bodyLength}.");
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
                    throw new InvalidOperationException(
                        "Dynamic collection string is not valid UTF-8.",
                        error);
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

    internal byte[] EncodeDetachedValue(
        AcaciaReferenceValueWriter owner,
        T value)
    {
        ArgumentNullException.ThrowIfNull(owner);
        AcaciaReferenceValueWriter nested = owner.CreateNested();
        WriteDetachedValue(nested, value);
        return nested.Finish();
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

    internal static void ValidateCopyTo<T>(T[]? array, int index, int count)
    {
        if (array == null)
            throw new ArgumentNullException(nameof(array));
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index));
        if (array.Length - index < count)
            throw new ArgumentException("Destination array is not long enough.", nameof(array));
    }

    internal static void ValidateNonGenericCopyTo(Array? array, int index, int count)
    {
        if (array == null)
            throw new ArgumentNullException(nameof(array));
        if (array.Rank != 1)
            throw new ArgumentException("Only single-dimensional arrays are supported.", nameof(array));
        if (array.GetLowerBound(0) != 0)
            throw new ArgumentException("Non-zero lower-bound arrays are not supported.", nameof(array));
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index));
        if (array.Length - index < count)
            throw new ArgumentException("Destination array is not long enough.", nameof(array));
    }
}
