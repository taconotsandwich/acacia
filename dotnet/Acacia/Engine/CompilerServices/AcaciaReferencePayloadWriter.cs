using System.Buffers.Binary;
using System.ComponentModel;
using Acacia.Engine.Input;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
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

    internal AcaciaReferencePayloadWriter(ScriptReferenceGraphCapture graph, int localReferenceId)
    {
        _graph = graph;
        _localReferenceId = localReferenceId;
    }

    public int CurrentLocalReferenceId => _localReferenceId;

    public void BeginPayload(
        ulong concreteTypeId,
        int fixedBlobSize,
        uint[] dynamicFieldIds,
        string[] dynamicFieldNames
    )
    {
        ThrowIfFinished();
        if (_fixedBlob is not null)
            throw new InvalidOperationException("A reference payload can only be begun once.");
        if (concreteTypeId == 0)
            throw new ArgumentOutOfRangeException(
                nameof(concreteTypeId),
                "A reference payload needs a non-zero concrete type ID."
            );
        if (fixedBlobSize < 0)
            throw new ArgumentOutOfRangeException(
                nameof(fixedBlobSize),
                "A reference fixed blob size cannot be negative."
            );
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
            string name = dynamicFieldNames[index]
                ?? throw new ArgumentException("A dynamic field name cannot be null.", nameof(dynamicFieldNames));
            if (fieldId == 0 || fieldId <= previousId)
            {
                throw new ArgumentException(
                    "Dynamic field IDs must be nonzero, unique, and ascending.",
                    nameof(dynamicFieldIds)
                );
            }
            if (string.IsNullOrWhiteSpace(name))
                throw new ArgumentException(
                    "A dynamic field name cannot be empty or whitespace.",
                    nameof(dynamicFieldNames)
                );
            if (previous is not null && string.CompareOrdinal(previous, name) >= 0)
            {
                throw new ArgumentException(
                    "Dynamic field names must be unique and strictly ordinal-sorted.",
                    nameof(dynamicFieldNames)
                );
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

    public void WriteFixedValue<T>(int offset, T value, byte serializedTypeTag)
        where T : unmanaged
    {
        byte[] bytes = ScriptReferenceWireEncoding.EncodeUnmanaged(value, serializedTypeTag);
        WriteFixedBytes(offset, bytes);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public void WriteFixedValueBoxed(int offset, object? value, byte serializedTypeTag, Type managedType)
    {
        ArgumentNullException.ThrowIfNull(value);
        ArgumentNullException.ThrowIfNull(managedType);
        object normalized =
            managedType.IsEnum ? Convert.ChangeType(value, Enum.GetUnderlyingType(managedType))
            : U32MaskFields.IsMaskType(managedType) ? U32MaskFields.ToBits(value)
            : value;
        byte[] bytes = serializedTypeTag switch
        {
            ScriptReferenceWireEncoding.FixedTagF32 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (float)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagI32 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (int)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagBool => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (bool)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagF64 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (double)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagI64 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (long)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagI16 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (short)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagU32 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (uint)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagU64 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (ulong)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagVector2 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (System.Numerics.Vector2)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagVector3 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (System.Numerics.Vector3)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagVector4 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (System.Numerics.Vector4)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagQuaternion => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (System.Numerics.Quaternion)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagU8 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (byte)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagI8 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (sbyte)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagU16 => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (ushort)normalized,
                serializedTypeTag
            ),
            ScriptReferenceWireEncoding.FixedTagChar => ScriptReferenceWireEncoding.EncodeUnmanaged(
                (char)normalized,
                serializedTypeTag
            ),
            _ => throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} cannot be captured through boxed fixed storage."
            ),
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

    public void WriteDynamicFieldBytes(uint fieldId, string fieldName, ReadOnlySpan<byte> value)
    {
        ThrowIfFinished();
        RequireBegun();
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        int index = Array.BinarySearch(_dynamicFieldIds!, fieldId);
        if (index < 0 || !string.Equals(_dynamicFieldNames![index], fieldName, StringComparison.Ordinal))
        {
            throw new InvalidOperationException(
                $"Dynamic field '{fieldName}' is not declared by the current reference payload."
            );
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

    public void WriteDynamicValue<T>(uint fieldId, string fieldName, T value, AcaciaReferenceValueEncoder<T> encoder)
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
        AcaciaReferenceValueEncoder<T> encoder
    ) => WriteDynamicSequence(fieldId, fieldName, values, encoder);

    public void WriteDynamicList<T>(
        uint fieldId,
        string fieldName,
        List<T>? values,
        AcaciaReferenceValueEncoder<T> encoder
    ) => WriteDynamicSequence(fieldId, fieldName, values, encoder);

    public void WriteDynamicSet<T>(
        uint fieldId,
        string fieldName,
        HashSet<T>? values,
        AcaciaReferenceValueEncoder<T> encoder
    )
    {
        ArgumentNullException.ThrowIfNull(encoder);
        if (values is null)
        {
            WriteDynamicFieldBytes(fieldId, fieldName, ScriptReferenceWireEncoding.NullPayload());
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
        AcaciaReferenceValueEncoder<TValue> valueEncoder
    )
        where TKey : notnull
    {
        ArgumentNullException.ThrowIfNull(keyEncoder);
        ArgumentNullException.ThrowIfNull(valueEncoder);
        if (values is null)
        {
            WriteDynamicFieldBytes(fieldId, fieldName, ScriptReferenceWireEncoding.NullPayload());
            return;
        }

        var keyedValues = new List<(byte[] Key, TValue Value)>(values.Count);
        foreach ((TKey key, TValue value) in values)
            keyedValues.Add((EncodeValue(key, keyEncoder), value));
        keyedValues.Sort(
            static (left, right) => ScriptReferenceWireEncoding.ByteArrayComparer.Instance.Compare(left.Key, right.Key)
        );
        for (int index = 1; index < keyedValues.Count; index++)
        {
            if (keyedValues[index - 1].Key.AsSpan().SequenceEqual(keyedValues[index].Key))
            {
                throw new InvalidOperationException("A dynamic dictionary contains duplicate serialized keys.");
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
                _dynamicFieldNames.Where((_, index) => !_dynamicFields.ContainsKey(_dynamicFieldIds![index]))
            );
            throw new InvalidOperationException(
                $"Reference payload capture did not write every declared dynamic field. Missing: {missing}."
            );
        }

        var dynamicFields = new ScriptReferenceCapturedDynamicField[_dynamicFieldNames.Length];
        for (int index = 0; index < _dynamicFieldNames.Length; index++)
        {
            uint fieldId = _dynamicFieldIds![index];
            string name = _dynamicFieldNames[index];
            dynamicFields[index] = new ScriptReferenceCapturedDynamicField(fieldId, name, _dynamicFields[fieldId]);
        }
        return new ScriptReferenceCapturedPayload(_concreteTypeId, _fixedBlob!, dynamicFields);
    }

    private void WriteDynamicSequence<T>(
        uint fieldId,
        string fieldName,
        IReadOnlyCollection<T>? values,
        AcaciaReferenceValueEncoder<T> encoder
    )
    {
        ArgumentNullException.ThrowIfNull(encoder);
        if (values is null)
        {
            WriteDynamicFieldBytes(fieldId, fieldName, ScriptReferenceWireEncoding.NullPayload());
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
                throw new InvalidOperationException($"A dynamic collection contains duplicate serialized {label}s.");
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
                $"Fixed payload range [{offset}, {checked((long)offset + value.Length)}) exceeds blob size "
                    + $"{fixedBlob.Length}."
            );
        }
        for (int index = offset; index < offset + value.Length; index++)
        {
            if (_fixedWrites![index])
                throw new InvalidOperationException(
                    "Reference payload fixed fields overlap or were written more than once."
                );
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
