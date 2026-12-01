using System.Buffers.Binary;
using System.ComponentModel;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Shared;

namespace Acacia.Engine.Serialization;

[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class AcaciaReferenceValueWriter
{
    private readonly ScriptReferenceGraphCapture? _graph;
    private readonly List<byte> _bytes = new();
    private readonly List<ScriptReferenceCanonicalSlot>? _canonicalSlots;
    private bool _finished;

    internal AcaciaReferenceValueWriter(ScriptReferenceGraphCapture graph)
    {
        _graph = graph;
    }

    internal static AcaciaReferenceValueWriter CreateNonReference() => new();

    private AcaciaReferenceValueWriter()
    {
    }

    private AcaciaReferenceValueWriter(bool canonical)
    {
        if (!canonical)
            throw new ArgumentOutOfRangeException(nameof(canonical));
        _canonicalSlots = new List<ScriptReferenceCanonicalSlot>();
    }

    public void WriteUnmanaged<T>(T value, byte serializedTypeTag)
        where T : unmanaged =>
        Append(ScriptReferenceWireEncoding.EncodeUnmanaged(value, serializedTypeTag));

    public void WriteString(string? value)
    {
        ThrowIfFinished();
        byte[] bytes;
        try
        {
            bytes = ScriptReferenceWireEncoding.EncodeNullableString(value);
        }
        catch (EncoderFallbackException error)
        {
            throw new ArgumentException("A serialized reference string must contain valid Unicode.", nameof(value), error);
        }
        Append(bytes);
    }

    public void WriteReference(object? value)
    {
        if (_canonicalSlots is not null)
        {
            int offset = _bytes.Count;
            Span<byte> placeholder = stackalloc byte[sizeof(ulong)];
            placeholder.Clear();
            Append(placeholder);
            _canonicalSlots.Add(new ScriptReferenceCanonicalSlot(
                offset,
                ScriptReferenceCanonicalIdentity.Create(value)));
            return;
        }

        if (_graph is null)
        {
            throw new InvalidOperationException(
                "A non-reference value writer cannot encode serialized reference IDs.");
        }

        ulong encoded = _graph.EncodeReference(value);
        Span<byte> bytes = stackalloc byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(bytes, encoded);
        Append(bytes);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public void WriteCollectionValue<T>(
        T value,
        byte serializedTypeTag,
        Func<T, byte[]>? encodeAggregate,
        Func<byte[], T>? decodeAggregate,
        bool isHashRole)
    {
        ScriptCollectionCodec<T> codec = serializedTypeTag ==
            ScriptReferenceWireEncoding.FixedTagReferenceRid
            ? encodeAggregate is null && decodeAggregate is null
                ? ScriptCollectionCodec<T>.CreateReferenceRid()
                : throw new InvalidOperationException(
                    "A direct RID collection role cannot carry aggregate codec delegates.")
            : AcaciaScript.CreateCollectionRoleCodec(
                serializedTypeTag,
                encodeAggregate,
                decodeAggregate,
                isHashRole);
        codec.WriteDetachedValue(this, value);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public void WriteReferenceAggregateCollectionValue<T>(
        T value,
        AcaciaReferenceValueEncoder<T> encodeAggregate,
        AcaciaReferenceAggregateDecoder<T> decodeAggregate,
        bool isHashRole)
    {
        ScriptCollectionCodec<T> codec =
            AcaciaScript.CreateReferenceAggregateCollectionRoleCodec(
                encodeAggregate,
                decodeAggregate,
                isHashRole);
        codec.WriteDetachedValue(this, value);
    }

    public void WriteAggregate<T>(T value, AcaciaReferenceValueEncoder<T> encoder)
    {
        ArgumentNullException.ThrowIfNull(encoder);
        AcaciaReferenceValueWriter nested = CreateNested();
        encoder(nested, value);
        AppendNestedAggregate(nested);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public void WriteEncodedAggregate(byte[] value)
    {
        ArgumentNullException.ThrowIfNull(value);
        if (value.Length < sizeof(int))
        {
            throw new ArgumentException(
                "An encoded aggregate value is missing its body-length prefix.",
                nameof(value));
        }
        int bodyLength = BinaryPrimitives.ReadInt32LittleEndian(value);
        if (bodyLength < 0 || bodyLength != value.Length - sizeof(int))
        {
            throw new ArgumentException(
                $"An encoded aggregate value declared body length {bodyLength} but supplied " +
                $"{value.Length - sizeof(int)} bytes.",
                nameof(value));
        }
        Append(value);
    }

    internal void WriteSerializedBytes(ReadOnlySpan<byte> value) => Append(value);

    internal AcaciaReferenceValueWriter CreateNested() =>
        _canonicalSlots is not null
            ? new AcaciaReferenceValueWriter(canonical: true)
            : _graph is not null
                ? new AcaciaReferenceValueWriter(_graph)
                : CreateNonReference();

    internal void AppendNestedAggregate(AcaciaReferenceValueWriter nested)
    {
        ArgumentNullException.ThrowIfNull(nested);
        if ((_canonicalSlots is null) != (nested._canonicalSlots is null) ||
            (_graph is null) != (nested._graph is null))
        {
            throw new InvalidOperationException(
                "An aggregate reference value writer cannot mix encoding modes.");
        }

        if (_canonicalSlots is null)
        {
            byte[] body = nested.Finish();
            WriteInt32(body.Length);
            Append(body);
            return;
        }

        ScriptReferenceCanonicalValue canonical = nested.FinishCanonical();
        WriteInt32(canonical.Bytes.Length);
        int bodyOffset = _bytes.Count;
        Append(canonical.Bytes);
        foreach (ScriptReferenceCanonicalSlot slot in canonical.Slots)
        {
            _canonicalSlots.Add(slot with
            {
                Offset = checked(bodyOffset + slot.Offset),
            });
        }
    }

    internal static ScriptReferenceCanonicalValue Canonicalize<T>(
        T value,
        AcaciaReferenceValueEncoder<T> encoder)
    {
        ArgumentNullException.ThrowIfNull(encoder);
        var writer = new AcaciaReferenceValueWriter(canonical: true);
        encoder(writer, value);
        return writer.FinishCanonical();
    }

    internal byte[] Finish()
    {
        ThrowIfFinished();
        if (_canonicalSlots is not null)
        {
            throw new InvalidOperationException(
                "A canonical reference value writer must be finished as a canonical value.");
        }
        _finished = true;
        return _bytes.ToArray();
    }

    private ScriptReferenceCanonicalValue FinishCanonical()
    {
        ThrowIfFinished();
        if (_canonicalSlots is null)
        {
            throw new InvalidOperationException(
                "A graph reference value writer cannot be finished as a canonical value.");
        }
        _finished = true;
        return new ScriptReferenceCanonicalValue(
            _bytes.ToArray(),
            _canonicalSlots.ToArray());
    }

    private void WriteInt32(int value)
    {
        Span<byte> bytes = stackalloc byte[sizeof(int)];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, value);
        Append(bytes);
    }

    private void Append(ReadOnlySpan<byte> value)
    {
        ThrowIfFinished();
        int oldCount = _bytes.Count;
        int newCount = checked(oldCount + value.Length);
        if (_bytes.Capacity < newCount)
            _bytes.Capacity = newCount;
        for (int index = 0; index < value.Length; index++)
            _bytes.Add(value[index]);
    }

    private void ThrowIfFinished()
    {
        if (_finished)
            throw new InvalidOperationException("A finished reference value cannot be modified.");
    }
}

internal sealed class ScriptReferenceCanonicalValue : IEquatable<ScriptReferenceCanonicalValue>
{
    internal ScriptReferenceCanonicalValue(
        byte[] bytes,
        ScriptReferenceCanonicalSlot[] slots)
    {
        Bytes = bytes;
        Slots = slots;
    }

    internal byte[] Bytes { get; }
    internal ScriptReferenceCanonicalSlot[] Slots { get; }

    public bool Equals(ScriptReferenceCanonicalValue? other)
    {
        if (other is null || !Bytes.AsSpan().SequenceEqual(other.Bytes) ||
            Slots.Length != other.Slots.Length)
        {
            return false;
        }
        for (int index = 0; index < Slots.Length; index++)
        {
            if (Slots[index].Offset != other.Slots[index].Offset ||
                !Slots[index].Identity.Equals(other.Slots[index].Identity))
            {
                return false;
            }
        }
        return true;
    }

    public override bool Equals(object? obj) =>
        obj is ScriptReferenceCanonicalValue other && Equals(other);

    public override int GetHashCode()
    {
        var hash = new HashCode();
        foreach (byte value in Bytes)
            hash.Add(value);
        foreach (ScriptReferenceCanonicalSlot slot in Slots)
        {
            hash.Add(slot.Offset);
            hash.Add(slot.Identity);
        }
        return hash.ToHashCode();
    }
}

internal readonly record struct ScriptReferenceCanonicalSlot(
    int Offset,
    ScriptReferenceCanonicalIdentity Identity);

internal readonly struct ScriptReferenceCanonicalIdentity :
    IEquatable<ScriptReferenceCanonicalIdentity>
{
    private readonly IAcaciaReferenceObject? _detached;
    private readonly ReferenceAttachment _attachment;
    private readonly byte _kind;

    private ScriptReferenceCanonicalIdentity(
        IAcaciaReferenceObject? detached,
        ReferenceAttachment attachment,
        byte kind)
    {
        _detached = detached;
        _attachment = attachment;
        _kind = kind;
    }

    internal static ScriptReferenceCanonicalIdentity Create(object? value)
    {
        value = ScriptReferenceRuntime.StoredReferenceIdentity(value);
        if (value is null)
            return new ScriptReferenceCanonicalIdentity(null, default, kind: 0);
        if (value is not IAcaciaReferenceObject reference)
        {
            throw new InvalidOperationException(
                "A serialized reference value was not processed by the Acacia reference weaver.");
        }

        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        return attachment.State switch
        {
            ReferenceAttachmentState.Detached =>
                new ScriptReferenceCanonicalIdentity(reference, attachment, kind: 1),
            ReferenceAttachmentState.Attached =>
                new ScriptReferenceCanonicalIdentity(null, attachment, kind: 2),
            ReferenceAttachmentState.Collected => throw new InvalidOperationException(
                $"Collected RID {attachment.ReferenceId} cannot participate in a serialized reference aggregate hash role."),
            _ => throw new InvalidOperationException(
                $"Unknown reference attachment state {attachment.State}."),
        };
    }

    public bool Equals(ScriptReferenceCanonicalIdentity other)
    {
        if (_kind != other._kind)
            return false;
        return _kind switch
        {
            0 => true,
            1 => ReferenceEquals(_detached, other._detached),
            2 => _attachment.EntityBits == other._attachment.EntityBits &&
                 _attachment.TableOwnerId == other._attachment.TableOwnerId &&
                 _attachment.ReferenceId == other._attachment.ReferenceId,
            _ => false,
        };
    }

    public override bool Equals(object? obj) =>
        obj is ScriptReferenceCanonicalIdentity other && Equals(other);

    public override int GetHashCode() => _kind switch
    {
        0 => 0,
        1 => RuntimeHelpers.GetHashCode(_detached!),
        2 => HashCode.Combine(
            _attachment.EntityBits,
            _attachment.TableOwnerId,
            _attachment.ReferenceId),
        _ => 0,
    };
}

internal readonly record struct ScriptReferenceCapturedPayload(
    ulong ConcreteTypeId,
    byte[] FixedBlob,
    ScriptReferenceCapturedDynamicField[] DynamicFields);

internal sealed record ScriptReferenceCapturedDynamicField(
    uint FieldId,
    string FieldName,
    byte[] Data);

internal static class ScriptReferenceWireEncoding
{
    internal const byte FixedTagF32 = ScriptFieldTagContract.F32;
    internal const byte FixedTagI32 = ScriptFieldTagContract.I32;
    internal const byte FixedTagBool = ScriptFieldTagContract.Bool;
    internal const byte FixedTagF64 = ScriptFieldTagContract.F64;
    internal const byte FixedTagI64 = ScriptFieldTagContract.I64;
    internal const byte FixedTagI16 = ScriptFieldTagContract.I16;
    internal const byte FixedTagU32 = ScriptFieldTagContract.U32;
    internal const byte FixedTagU64 = ScriptFieldTagContract.U64;
    internal const byte FixedTagVector2 = ScriptFieldTagContract.Vector2;
    internal const byte FixedTagVector3 = ScriptFieldTagContract.Vector3;
    internal const byte FixedTagVector4 = ScriptFieldTagContract.Vector4;
    internal const byte FixedTagQuaternion = ScriptFieldTagContract.Quaternion;
    internal const byte FixedTagU8 = ScriptFieldTagContract.U8;
    internal const byte DynamicTagString = ScriptFieldTagContract.String;
    internal const byte FixedTagI8 = ScriptFieldTagContract.I8;
    internal const byte FixedTagU16 = ScriptFieldTagContract.U16;
    internal const byte FixedTagChar = ScriptFieldTagContract.Char;
    internal const byte FixedTagAssetReference = ScriptFieldTagContract.AssetRef;
    internal const byte FixedTagNodeReference = ScriptFieldTagContract.WorldRef;
    internal const byte DynamicTagAggregate = ScriptFieldTagContract.Aggregate;
    internal const byte FixedTagReferenceRid = ScriptFieldTagContract.ReferenceRid;

    /// <summary>A new four-byte <c>-1</c> length prefix: the wire form of a null string or collection.</summary>
    internal static byte[] NullPayload() => [0xFF, 0xFF, 0xFF, 0xFF];

    /// <summary>
    /// Encodes a little-endian <c>Int32</c> byte length (<c>-1</c> for null) followed by the strict
    /// UTF-8 bytes. Invalid UTF-16 throws <see cref="EncoderFallbackException"/>.
    /// </summary>
    internal static byte[] EncodeNullableString(string? value)
    {
        if (value is null)
            return NullPayload();

        int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(value);
        byte[] payload = new byte[checked(sizeof(int) + byteCount)];
        BinaryPrimitives.WriteInt32LittleEndian(payload, byteCount);
        RuntimeReferenceGuards.StrictUtf8.GetBytes(value, payload.AsSpan(sizeof(int)));
        return payload;
    }

    /// <summary>
    /// The byte width of a fixed-width serialized type tag. False for the string, aggregate and RID
    /// tags and for unknown tags.
    /// </summary>
    internal static bool TryGetFixedWidth(byte serializedTypeTag, out int width) =>
        ScriptFieldTagContract.TryGetWireFixedWidth(serializedTypeTag, out width);

    internal static byte[] EncodeUnmanaged<T>(T value, byte serializedTypeTag)
        where T : unmanaged
    {
        if (!BitConverter.IsLittleEndian)
        {
            throw new PlatformNotSupportedException(
                "Acacia reference payload capture requires a little-endian target.");
        }
        if (serializedTypeTag is DynamicTagString or DynamicTagAggregate or FixedTagReferenceRid)
        {
            throw new InvalidOperationException(
                $"Serialized type tag {serializedTypeTag} requires its dedicated reference payload writer.");
        }

        if (!TryGetFixedWidth(serializedTypeTag, out int expectedWidth))
        {
            throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} is not a supported unmanaged tag.");
        }
        int actualWidth = Unsafe.SizeOf<T>();
        if (actualWidth != expectedWidth)
        {
            throw new InvalidOperationException(
                $"Managed value width {actualWidth} does not match serialized type tag {serializedTypeTag} width {expectedWidth}.");
        }

        var bytes = new byte[actualWidth];
        MemoryMarshal.Write(bytes.AsSpan(), in value);
        return bytes;
    }

    internal sealed class ByteArrayComparer : IComparer<byte[]>
    {
        internal static ByteArrayComparer Instance { get; } = new();

        public int Compare(byte[]? left, byte[]? right)
        {
            if (ReferenceEquals(left, right))
                return 0;
            if (left is null)
                return -1;
            if (right is null)
                return 1;
            return left.AsSpan().SequenceCompareTo(right);
        }
    }
}
