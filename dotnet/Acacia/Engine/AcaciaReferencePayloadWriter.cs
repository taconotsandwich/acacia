using System.Buffers.Binary;
using System.ComponentModel;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public delegate void AcaciaReferenceValueEncoder<T>(
    AcaciaReferenceValueWriter writer,
    T value);

[EditorBrowsable(EditorBrowsableState.Never)]
public delegate object? AcaciaReferenceValueResolver(
    string aggregatePath,
    ulong referenceId);

[EditorBrowsable(EditorBrowsableState.Never)]
public delegate T AcaciaReferenceAggregateDecoder<T>(
    byte[] payload,
    AcaciaReferenceValueResolver resolver);

[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class AcaciaReferencePayloadWriter
{
    private readonly ScriptReferenceGraphCapture _graph;
    private readonly int _localReferenceId;
    private byte[]? _fixedBlob;
    private bool[]? _fixedWrites;
    private uint[]? _dynamicFieldIds;
    private string[]? _dynamicFieldNames;
    private Dictionary<uint, byte[]>? _dynamicFields;
    private ulong _concreteTypeId;
    private bool _finished;

    internal AcaciaReferencePayloadWriter(
        ScriptReferenceGraphCapture graph,
        int localReferenceId)
    {
        _graph = graph;
        _localReferenceId = localReferenceId;
    }

    public int CurrentLocalReferenceId => _localReferenceId;

    public void BeginPayload(
        ulong concreteTypeId,
        int fixedBlobSize,
        uint[] dynamicFieldIds,
        string[] dynamicFieldNames)
    {
        ThrowIfFinished();
        if (_fixedBlob is not null)
            throw new InvalidOperationException("A reference payload can only be begun once.");
        if (concreteTypeId == 0)
            throw new ArgumentOutOfRangeException(nameof(concreteTypeId), "A reference payload needs a non-zero concrete type ID.");
        if (fixedBlobSize < 0)
            throw new ArgumentOutOfRangeException(nameof(fixedBlobSize), "A reference fixed blob size cannot be negative.");
        ArgumentNullException.ThrowIfNull(dynamicFieldIds);
        ArgumentNullException.ThrowIfNull(dynamicFieldNames);
        if (dynamicFieldIds.Length != dynamicFieldNames.Length)
            throw new ArgumentException("Dynamic field IDs and names must have equal lengths.");

        var ids = new uint[dynamicFieldIds.Length];
        var names = new string[dynamicFieldNames.Length];
        string? previous = null;
        uint previousId = 0;
        for (int index = 0; index < dynamicFieldNames.Length; index++)
        {
            uint fieldId = dynamicFieldIds[index];
            string name = dynamicFieldNames[index] ??
                throw new ArgumentException("A dynamic field name cannot be null.", nameof(dynamicFieldNames));
            if (fieldId == 0 || fieldId <= previousId)
            {
                throw new ArgumentException(
                    "Dynamic field IDs must be nonzero, unique, and ascending.",
                    nameof(dynamicFieldIds));
            }
            if (string.IsNullOrWhiteSpace(name))
                throw new ArgumentException("A dynamic field name cannot be empty or whitespace.", nameof(dynamicFieldNames));
            if (previous is not null && string.CompareOrdinal(previous, name) >= 0)
            {
                throw new ArgumentException(
                    "Dynamic field names must be unique and strictly ordinal-sorted.",
                    nameof(dynamicFieldNames));
            }
            ids[index] = fieldId;
            names[index] = name;
            previous = name;
            previousId = fieldId;
        }

        _concreteTypeId = concreteTypeId;
        _fixedBlob = new byte[fixedBlobSize];
        _fixedWrites = new bool[fixedBlobSize];
        _dynamicFieldIds = ids;
        _dynamicFieldNames = names;
        _dynamicFields = new Dictionary<uint, byte[]>(names.Length);
    }

    public void WriteFixedValue<T>(
        int offset,
        T value,
        byte serializedTypeTag)
        where T : unmanaged
    {
        byte[] bytes = ScriptReferenceWireEncoding.EncodeUnmanaged(value, serializedTypeTag);
        WriteFixedBytes(offset, bytes);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public void WriteFixedValueBoxed(
        int offset,
        object? value,
        byte serializedTypeTag,
        Type managedType)
    {
        ArgumentNullException.ThrowIfNull(value);
        ArgumentNullException.ThrowIfNull(managedType);
        object normalized = managedType.IsEnum
            ? Convert.ChangeType(value, Enum.GetUnderlyingType(managedType))
            : value;
        byte[] bytes = serializedTypeTag switch
        {
            ScriptReferenceWireEncoding.FixedTagF32 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((float)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagI32 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((int)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagBool =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((bool)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagF64 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((double)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagI64 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((long)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagI16 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((short)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagU32 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((uint)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagU64 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((ulong)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagVector2 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged(
                    (System.Numerics.Vector2)normalized,
                    serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagVector3 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged(
                    (System.Numerics.Vector3)normalized,
                    serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagVector4 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged(
                    (System.Numerics.Vector4)normalized,
                    serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagQuaternion =>
                ScriptReferenceWireEncoding.EncodeUnmanaged(
                    (System.Numerics.Quaternion)normalized,
                    serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagU8 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((byte)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagI8 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((sbyte)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagU16 =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((ushort)normalized, serializedTypeTag),
            ScriptReferenceWireEncoding.FixedTagChar =>
                ScriptReferenceWireEncoding.EncodeUnmanaged((char)normalized, serializedTypeTag),
            _ => throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} cannot be captured through boxed fixed storage."),
        };
        WriteFixedBytes(offset, bytes);
    }

    public void WriteFixedReference(int offset, object? value)
    {
        ulong encoded = EncodeReferenceId(value);
        byte[] bytes = new byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(bytes, encoded);
        WriteFixedBytes(offset, bytes);
    }

    public ulong EncodeReferenceId(object? value) => _graph.EncodeReference(value);

    public void WriteDynamicFieldBytes(
        uint fieldId,
        string fieldName,
        ReadOnlySpan<byte> value)
    {
        ThrowIfFinished();
        RequireBegun();
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        int index = Array.BinarySearch(_dynamicFieldIds!, fieldId);
        if (index < 0 || !string.Equals(_dynamicFieldNames![index], fieldName, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Dynamic field '{fieldName}' is not declared by the current reference payload.");
        }
        if (!_dynamicFields!.TryAdd(fieldId, value.ToArray()))
            throw new InvalidOperationException($"Dynamic field '{fieldName}' was written more than once.");
    }

    public void WriteDynamicString(uint fieldId, string fieldName, string? value)
    {
        var writer = new AcaciaReferenceValueWriter(_graph);
        writer.WriteString(value);
        WriteDynamicFieldBytes(fieldId, fieldName, writer.Finish());
    }

    public void WriteDynamicReference(uint fieldId, string fieldName, object? value)
    {
        var writer = new AcaciaReferenceValueWriter(_graph);
        writer.WriteReference(value);
        WriteDynamicFieldBytes(fieldId, fieldName, writer.Finish());
    }

    public void WriteDynamicValue<T>(
        uint fieldId,
        string fieldName,
        T value,
        AcaciaReferenceValueEncoder<T> encoder)
    {
        ArgumentNullException.ThrowIfNull(encoder);
        var writer = new AcaciaReferenceValueWriter(_graph);
        encoder(writer, value);
        WriteDynamicFieldBytes(fieldId, fieldName, writer.Finish());
    }

    public void WriteDynamicArray<T>(
        uint fieldId,
        string fieldName,
        T[]? values,
        AcaciaReferenceValueEncoder<T> encoder) =>
        WriteDynamicSequence(fieldId, fieldName, values, encoder);

    public void WriteDynamicList<T>(
        uint fieldId,
        string fieldName,
        List<T>? values,
        AcaciaReferenceValueEncoder<T> encoder) =>
        WriteDynamicSequence(fieldId, fieldName, values, encoder);

    public void WriteDynamicSet<T>(
        uint fieldId,
        string fieldName,
        HashSet<T>? values,
        AcaciaReferenceValueEncoder<T> encoder)
    {
        ArgumentNullException.ThrowIfNull(encoder);
        if (values is null)
        {
            WriteDynamicFieldBytes(fieldId, fieldName, ScriptReferenceWireEncoding.NullCollection);
            return;
        }

        var encoded = new List<byte[]>(values.Count);
        foreach (T value in values)
            encoded.Add(EncodeValue(value, encoder));
        encoded.Sort(ScriptReferenceWireEncoding.ByteArrayComparer.Instance);
        RejectDuplicateSerializedValues(encoded, "set element");
        WriteDynamicFieldBytes(fieldId, fieldName, EncodeSequence(encoded));
    }

    public void WriteDynamicDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        Dictionary<TKey, TValue>? values,
        AcaciaReferenceValueEncoder<TKey> keyEncoder,
        AcaciaReferenceValueEncoder<TValue> valueEncoder)
        where TKey : notnull
    {
        ArgumentNullException.ThrowIfNull(keyEncoder);
        ArgumentNullException.ThrowIfNull(valueEncoder);
        if (values is null)
        {
            WriteDynamicFieldBytes(fieldId, fieldName, ScriptReferenceWireEncoding.NullCollection);
            return;
        }

        var keyedValues = new List<(byte[] Key, TValue Value)>(values.Count);
        foreach ((TKey key, TValue value) in values)
            keyedValues.Add((EncodeValue(key, keyEncoder), value));
        keyedValues.Sort(static (left, right) =>
            ScriptReferenceWireEncoding.ByteArrayComparer.Instance.Compare(left.Key, right.Key));
        for (int index = 1; index < keyedValues.Count; index++)
        {
            if (keyedValues[index - 1].Key.AsSpan().SequenceEqual(keyedValues[index].Key))
            {
                throw new InvalidOperationException(
                    "A dynamic dictionary contains duplicate serialized keys.");
            }
        }

        var encoded = new List<(byte[] Key, byte[] Value)>(keyedValues.Count);
        foreach ((byte[] key, TValue value) in keyedValues)
            encoded.Add((key, EncodeValue(value, valueEncoder)));

        int capacity = sizeof(int);
        foreach ((byte[] key, byte[] value) in encoded)
            capacity = checked(capacity + key.Length + value.Length);
        var bytes = new byte[capacity];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, encoded.Count);
        int offset = sizeof(int);
        foreach ((byte[] key, byte[] value) in encoded)
        {
            key.CopyTo(bytes, offset);
            offset += key.Length;
            value.CopyTo(bytes, offset);
            offset += value.Length;
        }
        WriteDynamicFieldBytes(fieldId, fieldName, bytes);
    }

    internal ScriptReferenceCapturedPayload Finish()
    {
        ThrowIfFinished();
        RequireBegun();
        _finished = true;

        if (_dynamicFields!.Count != _dynamicFieldNames!.Length)
        {
            string missing = string.Join(
                ", ",
                _dynamicFieldNames.Where((_, index) =>
                    !_dynamicFields.ContainsKey(_dynamicFieldIds![index])));
            throw new InvalidOperationException(
                $"Reference payload capture did not write every declared dynamic field. Missing: {missing}.");
        }

        var dynamicFields = new ScriptReferenceCapturedDynamicField[_dynamicFieldNames.Length];
        for (int index = 0; index < _dynamicFieldNames.Length; index++)
        {
            uint fieldId = _dynamicFieldIds![index];
            string name = _dynamicFieldNames[index];
            dynamicFields[index] = new ScriptReferenceCapturedDynamicField(
                fieldId,
                name,
                _dynamicFields[fieldId]);
        }
        return new ScriptReferenceCapturedPayload(
            _concreteTypeId,
            _fixedBlob!,
            dynamicFields);
    }

    private void WriteDynamicSequence<T>(
        uint fieldId,
        string fieldName,
        IReadOnlyCollection<T>? values,
        AcaciaReferenceValueEncoder<T> encoder)
    {
        ArgumentNullException.ThrowIfNull(encoder);
        if (values is null)
        {
            WriteDynamicFieldBytes(fieldId, fieldName, ScriptReferenceWireEncoding.NullCollection);
            return;
        }

        var encoded = new List<byte[]>(values.Count);
        foreach (T value in values)
            encoded.Add(EncodeValue(value, encoder));
        WriteDynamicFieldBytes(fieldId, fieldName, EncodeSequence(encoded));
    }

    private byte[] EncodeValue<T>(T value, AcaciaReferenceValueEncoder<T> encoder)
    {
        var writer = new AcaciaReferenceValueWriter(_graph);
        encoder(writer, value);
        return writer.Finish();
    }

    private static byte[] EncodeSequence(List<byte[]> values)
    {
        int capacity = sizeof(int);
        foreach (byte[] value in values)
            capacity = checked(capacity + value.Length);
        var bytes = new byte[capacity];
        BinaryPrimitives.WriteInt32LittleEndian(bytes, values.Count);
        int offset = sizeof(int);
        foreach (byte[] value in values)
        {
            value.CopyTo(bytes, offset);
            offset += value.Length;
        }
        return bytes;
    }

    private static void RejectDuplicateSerializedValues(List<byte[]> values, string label)
    {
        for (int index = 1; index < values.Count; index++)
        {
            if (values[index - 1].AsSpan().SequenceEqual(values[index]))
            {
                throw new InvalidOperationException(
                    $"A dynamic collection contains duplicate serialized {label}s.");
            }
        }
    }

    private void WriteFixedBytes(int offset, ReadOnlySpan<byte> value)
    {
        ThrowIfFinished();
        RequireBegun();
        byte[] fixedBlob = _fixedBlob!;
        if (offset < 0 || value.Length > fixedBlob.Length || offset > fixedBlob.Length - value.Length)
        {
            throw new ArgumentOutOfRangeException(
                nameof(offset),
                $"Fixed payload range [{offset}, {checked((long)offset + value.Length)}) exceeds blob size {fixedBlob.Length}.");
        }
        for (int index = offset; index < offset + value.Length; index++)
        {
            if (_fixedWrites![index])
                throw new InvalidOperationException("Reference payload fixed fields overlap or were written more than once.");
        }
        value.CopyTo(fixedBlob.AsSpan(offset));
        Array.Fill(_fixedWrites!, true, offset, value.Length);
    }

    private void RequireBegun()
    {
        if (_fixedBlob is null)
            throw new InvalidOperationException("BeginPayload must be called before writing a reference payload.");
    }

    private void ThrowIfFinished()
    {
        if (_finished)
            throw new InvalidOperationException("A finished reference payload cannot be modified.");
    }
}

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
        if (value is null)
        {
            WriteInt32(-1);
            return;
        }

        byte[] bytes;
        try
        {
            bytes = ScriptReferenceWireEncoding.StrictUtf8.GetBytes(value);
        }
        catch (EncoderFallbackException error)
        {
            throw new ArgumentException("A serialized reference string must contain valid Unicode.", nameof(value), error);
        }
        WriteInt32(bytes.Length);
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
    internal const byte FixedTagF32 = 0;
    internal const byte FixedTagI32 = 1;
    internal const byte FixedTagBool = 2;
    internal const byte FixedTagF64 = 3;
    internal const byte FixedTagI64 = 4;
    internal const byte FixedTagI16 = 5;
    internal const byte FixedTagU32 = 6;
    internal const byte FixedTagU64 = 7;
    internal const byte FixedTagVector2 = 8;
    internal const byte FixedTagVector3 = 9;
    internal const byte FixedTagVector4 = 10;
    internal const byte FixedTagQuaternion = 11;
    internal const byte FixedTagU8 = 12;
    internal const byte DynamicTagString = 13;
    internal const byte FixedTagI8 = 14;
    internal const byte FixedTagU16 = 15;
    internal const byte FixedTagChar = 16;
    internal const byte FixedTagAssetReference = 17;
    internal const byte FixedTagNodeReference = 18;
    internal const byte DynamicTagAggregate = 19;
    internal const byte FixedTagReferenceRid = 20;

    internal static readonly UTF8Encoding StrictUtf8 = new(false, true);
    internal static readonly byte[] NullCollection = [0xFF, 0xFF, 0xFF, 0xFF];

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

        int expectedWidth = serializedTypeTag switch
        {
            FixedTagBool or FixedTagU8 or FixedTagI8 => 1,
            FixedTagI16 or FixedTagU16 or FixedTagChar => 2,
            FixedTagF32 or FixedTagI32 or FixedTagU32 => 4,
            FixedTagF64 or FixedTagI64 or FixedTagU64 or FixedTagVector2 => 8,
            FixedTagVector3 => 12,
            FixedTagVector4 or
                FixedTagQuaternion or
                FixedTagAssetReference or
                FixedTagNodeReference => 16,
            _ => throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} is not a supported unmanaged tag."),
        };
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
