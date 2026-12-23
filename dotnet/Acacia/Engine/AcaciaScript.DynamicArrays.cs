using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Engine.Serialization;
using Acacia.Shared;

namespace Acacia.Engine;

public abstract partial class AcaciaScript
{
    /// <summary>
    /// Copy the field's stored bytes out of native storage (the two-call
    /// count-then-fill contract) and decode the length-prefixed string wire
    /// format. Only called when the stamp is non-zero (the field is present).
    /// </summary>
    private string? MaterializeStringField(uint fieldId)
    {
        ScriptCachedDynamicField field = OwnerCache.DynamicField(fieldId);
        byte[] payload = field.Bytes.ToArray();
        return payload.Length < sizeof(int) ? null : DecodeStringPayload(payload);
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected bool IsDynamicCollectionNull(uint fieldId, string name)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);
        ScriptCachedDynamicField field = OwnerCache.DynamicField(fieldId);
        byte[] payload = field.Bytes.ToArray();
        if (payload.Length < sizeof(int))
            throw new InvalidOperationException($"Dynamic collection field '{name}' is missing its count prefix.");
        int count = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(payload);
        if (count < -1)
            throw new InvalidOperationException($"Dynamic collection field '{name}' has invalid count {count}.");
        bool isNull = count == -1;
        bool flaggedNull = (field.Flags & ScriptDynamicFieldFlags.IsNull) != 0;
        if (isNull != flaggedNull)
        {
            throw new InvalidDataException(
                $"Dynamic collection field '{name}' null flag disagrees with its authoritative payload."
            );
        }
        return isNull;
    }

    private byte[] MaterializeDynamicFieldPayload(uint fieldId) => OwnerCache.DynamicField(fieldId).Bytes.ToArray();

    internal byte[] ReadReferenceCollectionPayload(uint fieldId, string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        RequirePacketFieldThread();
        return OwnerCache.DynamicReferenceField(fieldId).Bytes.ToArray();
    }

    internal ulong ReferenceCollectionVersion(uint fieldId, string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        RequireCollectionThread();
        return OwnerCache.DynamicReferenceField(fieldId).ManagedVersion;
    }

    /// <summary>Store a string field's bytes in native storage, advancing its stamp.</summary>
    private void StoreStringField(uint fieldId, string? value) =>
        StoreDynamicFieldPayload(fieldId, ScriptReferenceWireEncoding.EncodeNullableString(value));

    /// <summary>
    /// Store a variable-size field's already-encoded bytes in native
    /// <c>DynamicScriptFields</c>, advancing its change stamp. Shared by the woven
    /// string setter and the whole-array assignment path, both of which restamp the
    /// field by rewriting its full payload.
    /// </summary>
    private void StoreDynamicFieldPayload(uint fieldId, byte[] payload)
    {
        RequirePacketFieldThread();
        OwnerCache.WriteDynamic(fieldId, payload);
    }

    // -----------------------------------------------------------------
    // Woven single-dimension array accessors (Tier-3 element-level)
    //
    // The IL weaver rewrites each serialized array field's element loads/stores,
    // length reads, and whole-array assignments into calls to these helpers, so
    // the entity's native DynamicScriptFields payload is the AUTHORITATIVE home for
    // the array (there is no managed backing array). Element access goes straight
    // to native storage element-by-element rather than materialising the whole
    // array on the managed heap: a read copies one element out (a single fixed-
    // width FFI copy, or the two-call count/fill for a variable-width string
    // element), a write overwrites one element in place and restamps the field, and
    // a whole-array assignment (`arr = new T[n]`, `arr = null`) rewrites the entire
    // payload. Like the woven string and reference fields, the value lives in native
    // ECS storage and survives an ALC hot-reload there, so the generated serializer
    // skips it.
    //
    // Null semantics mirror a C# array reference: a null array (no value stored, or
    // a stored null collection) reports length -1 and refuses element access, which
    // these helpers raise as NullReferenceException — exactly what `nullArray[i]` or
    // `nullArray.Length` would throw. Arrays are fixed-length: element assignment
    // never resizes, and a resize is a whole-array assignment.
    // -----------------------------------------------------------------

    /// <summary>
    /// The element count of a woven array field. A null array (native length
    /// <c>-1</c>) throws <see cref="NullReferenceException"/>, matching
    /// <c>nullArray.Length</c>.
    /// </summary>
    /// <remarks>
    /// <c>protected</c> because the weaver-generated per-field forwarders live on
    /// <see cref="AcaciaScript"/>
    /// subclasses and invoke these helpers through <c>this</c>. Never authored API.
    /// </remarks>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected int ReadArrayLength(uint fieldId, string name)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        byte[] payload = MaterializeDynamicFieldPayload(fieldId);
        if (payload.Length < sizeof(int))
            throw new InvalidDataException($"Array field '{name}' is missing its count prefix.");
        int length = BinaryPrimitives.ReadInt32LittleEndian(payload);

        if (length < 0)
            throw new NullReferenceException($"Array field '{name}' on script '{GetType().FullName}' is null.");

        return length;
    }

    /// <summary>
    /// Read one fixed-width (unmanaged) element of a woven array field straight out
    /// of native storage. <paramref name="tag"/> is the element's dynamic type tag,
    /// which the native side uses to bound the element width.
    /// </summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected T ReadArrayElementValue<T>(uint fieldId, string name, int index, byte tag)
        where T : unmanaged
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        int size = Unsafe.SizeOf<T>();
        Span<byte> buffer = stackalloc byte[size];
        GetArrayElement(fieldId, name, index, tag, buffer);
        return Unsafe.ReadUnaligned<T>(ref MemoryMarshal.GetReference(buffer));
    }

    /// <summary>
    /// Overwrite one fixed-width (unmanaged) element of a woven array field in
    /// native storage, restamping the field.
    /// </summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayElementValue<T>(uint fieldId, string name, int index, byte tag, T value)
        where T : unmanaged
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        int size = Unsafe.SizeOf<T>();
        Span<byte> buffer = stackalloc byte[size];
        Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(buffer), value);
        SetArrayElement(fieldId, name, index, tag, buffer);
    }

    /// <summary>
    /// Read one string element of a woven array field, decoding the length-prefixed
    /// wire format. A <c>-1</c>-prefixed (null) element reads as <c>null</c>.
    /// </summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected string? ReadArrayElementString(uint fieldId, string name, int index)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        byte[] payload = GetArrayElementBytes(fieldId, name, index, ArrayElementStringTag);
        return DecodeStringPayload(payload);
    }

    /// <summary>Overwrite one string element of a woven array field, restamping the field.</summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayElementString(uint fieldId, string name, int index, string? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        SetArrayElement(
            fieldId,
            name,
            index,
            ArrayElementStringTag,
            ScriptReferenceWireEncoding.EncodeNullableString(value)
        );
    }

    /// <summary>
    /// Replace a woven array field's entire payload with the fixed-width (unmanaged)
    /// elements of <paramref name="value"/>, or a null collection when it is
    /// <c>null</c>. Backs a whole-array assignment (<c>arr = new T[n]</c>,
    /// <c>arr = null</c>), which restamps the field.
    /// </summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayValue<T>(uint fieldId, string name, byte tag, T[]? value)
        where T : unmanaged
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(fieldId, EncodeArrayValuePayload(value));
    }

    /// <summary>
    /// Replace a woven string-array field's entire payload, or a null collection
    /// when <paramref name="value"/> is <c>null</c>. Restamps the field.
    /// </summary>
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteArrayStringValue(uint fieldId, string name, string[]? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(fieldId, EncodeStringArrayPayload(value));
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected T ReadAggregateArrayElement<T>(uint fieldId, string name, int index, Func<byte[], T> decode)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);
        byte[] payload = GetArrayElementBytes(fieldId, name, index, ArrayElementAggregateTag);
        return ScriptCollectionCodec<T>.DecodeAggregate(payload, decode);
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteAggregateArrayElement<T>(uint fieldId, string name, int index, T value, Func<T, byte[]> encode)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);
        byte[] payload = ScriptCollectionCodec<T>.EncodeAggregate(value, encode);
        SetArrayElement(fieldId, name, index, ArrayElementAggregateTag, payload);
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    protected void WriteWholeAggregateArray<T>(uint fieldId, string name, T[]? value, Func<T, byte[]> encode)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Bits, CachedScriptTypeId);
        StoreDynamicFieldPayload(fieldId, EncodeAggregateSequence(value, encode));
    }

    /// <summary>The dynamic tag for a string element (<c>DynamicTagForCategory("string")</c>).</summary>
    private const byte ArrayElementStringTag = ScriptFieldTagContract.String;
    private const byte ArrayElementAggregateTag = ScriptFieldTagContract.Aggregate;

    /// <summary>
    /// Copy one element into <paramref name="destination"/> (sized to the element's
    /// fixed width). Throws <see cref="NullReferenceException"/> for a null array,
    /// <see cref="IndexOutOfRangeException"/> for an out-of-range index, and
    /// <see cref="EngineAccessException"/> for a hard access failure.
    /// </summary>
    private void GetArrayElement(uint fieldId, string name, int index, byte tag, Span<byte> destination)
    {
        byte[] element = GetArrayElementBytes(fieldId, name, index, tag);
        if (element.Length != destination.Length)
        {
            throw new InvalidDataException(
                $"Array field '{name}' element {index} has width {element.Length}; expected {destination.Length}."
            );
        }
        element.CopyTo(destination);
    }

    /// <summary>
    /// Copy one variable-width element out of native storage with the two-call
    /// count-then-fill contract, returning its exact bytes. Used for string
    /// elements whose length is not known a priori.
    /// </summary>
    private byte[] GetArrayElementBytes(uint fieldId, string name, int index, byte tag)
    {
        byte[] payload = MaterializeDynamicFieldPayload(fieldId);
        int count = ReadCollectionCount(payload, name);
        if (count < 0)
        {
            throw new NullReferenceException($"Array field '{name}' on script '{GetType().FullName}' is null.");
        }
        if ((uint)index >= (uint)count)
            throw new IndexOutOfRangeException(
                $"Index {index} is out of range for array field '{name}' on script '{GetType().FullName}'."
            );

        int offset = sizeof(int);
        for (int current = 0; current < count; current++)
        {
            int length = CollectionElementLength(payload.AsSpan(offset), tag, name, current);
            if (current == index)
                return payload.AsSpan(offset, length).ToArray();
            offset = checked(offset + length);
        }
        throw new InvalidDataException($"Array field '{name}' ended before element {index}.");
    }

    /// <summary>Overwrite one element with the bytes in <paramref name="source"/>.</summary>
    private void SetArrayElement(uint fieldId, string name, int index, byte tag, ReadOnlySpan<byte> source)
    {
        byte[] payload = MaterializeDynamicFieldPayload(fieldId);
        int count = ReadCollectionCount(payload, name);
        if (count < 0)
        {
            throw new NullReferenceException($"Array field '{name}' on script '{GetType().FullName}' is null.");
        }
        if ((uint)index >= (uint)count)
            throw new IndexOutOfRangeException(
                $"Index {index} is out of range for array field '{name}' on script '{GetType().FullName}'."
            );

        int offset = sizeof(int);
        for (int current = 0; current < count; current++)
        {
            int length = CollectionElementLength(payload.AsSpan(offset), tag, name, current);
            if (current == index)
            {
                var replacement = new byte[checked(payload.Length - length + source.Length)];
                payload.AsSpan(0, offset).CopyTo(replacement);
                source.CopyTo(replacement.AsSpan(offset));
                payload.AsSpan(offset + length).CopyTo(replacement.AsSpan(offset + source.Length));
                StoreDynamicFieldPayload(fieldId, replacement);
                return;
            }
            offset = checked(offset + length);
        }
        throw new InvalidDataException($"Array field '{name}' ended before element {index}.");
    }

    private static int ReadCollectionCount(byte[] payload, string name)
    {
        if (payload.Length < sizeof(int))
            throw new InvalidDataException($"Collection field '{name}' is missing its count prefix.");
        int count = BinaryPrimitives.ReadInt32LittleEndian(payload);
        if (count < -1)
            throw new InvalidDataException($"Collection field '{name}' has invalid count {count}.");
        return count;
    }

    private static int CollectionElementLength(ReadOnlySpan<byte> payload, byte tag, string name, int index)
    {
        int length;
        if (tag is ArrayElementStringTag or ArrayElementAggregateTag)
        {
            if (payload.Length < sizeof(int))
                throw new InvalidDataException($"Collection field '{name}' element {index} is truncated.");
            int bodyLength = BinaryPrimitives.ReadInt32LittleEndian(payload);
            if (tag == ArrayElementStringTag && bodyLength == -1)
                return sizeof(int);
            if (bodyLength < 0)
                throw new InvalidDataException(
                    $"Collection field '{name}' element {index} has invalid length {bodyLength}."
                );
            length = checked(sizeof(int) + bodyLength);
        }
        else
        {
            length = ScriptCollectionCodec<byte>.FixedSizeForTag(tag);
        }
        if (payload.Length < length)
            throw new InvalidDataException($"Collection field '{name}' element {index} is truncated.");
        return length;
    }

    /// <summary>
    /// Encode the fixed-width array wire format the native array codec reads: a
    /// little-endian <c>Int32</c> element count (<c>-1</c> for a null array)
    /// followed by each element's raw little-endian bytes.
    /// </summary>
    internal static byte[] EncodeArrayValuePayload<T>(T[]? value)
        where T : unmanaged
    {
        if (value == null)
            return ScriptReferenceWireEncoding.NullPayload();

        int size = Unsafe.SizeOf<T>();
        byte[] payload = new byte[4 + (size * value.Length)];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, value.Length);
        Span<byte> cursor = payload.AsSpan(4);
        for (int i = 0; i < value.Length; i++)
        {
            Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(cursor), value[i]);
            cursor = cursor.Slice(size);
        }

        return payload;
    }

    /// <summary>
    /// Encode the string array wire format: a little-endian <c>Int32</c> element
    /// count (<c>-1</c> for a null array) followed by each element's length-prefixed
    /// UTF-8 bytes (a <c>-1</c> prefix for a null element).
    /// </summary>
    internal static byte[] EncodeStringArrayPayload(string[]? value)
    {
        using var ms = new System.IO.MemoryStream();
        using var writer = new System.IO.BinaryWriter(ms);
        if (value == null)
        {
            writer.Write(-1);
        }
        else
        {
            writer.Write(value.Length);
            foreach (string? element in value)
            {
                byte[] elementPayload = ScriptReferenceWireEncoding.EncodeNullableString(element);
                writer.Write(elementPayload);
            }
        }

        writer.Flush();
        return ms.ToArray();
    }

    internal static byte[] EncodeAggregateSequence<T>(
        System.Collections.Generic.IReadOnlyList<T>? value,
        Func<T, byte[]> encode
    )
    {
        ArgumentNullException.ThrowIfNull(encode);
        using var stream = new System.IO.MemoryStream();
        using var writer = new System.IO.BinaryWriter(stream);
        if (value == null)
        {
            writer.Write(-1);
        }
        else
        {
            writer.Write(value.Count);
            for (int index = 0; index < value.Count; index++)
                writer.Write(ScriptCollectionCodec<T>.EncodeAggregate(value[index], encode));
        }
        writer.Flush();
        return stream.ToArray();
    }
}
