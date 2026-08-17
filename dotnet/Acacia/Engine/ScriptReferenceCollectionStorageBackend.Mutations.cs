using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal sealed partial class ScriptReferenceCollectionStorageBackend {

    private static int FindDictionaryKey<TKey>(
        ParsedDictionary dictionary,
        byte[] encodedKey,
        ScriptCollectionCodec<TKey> keyCodec)
    {
        for (int index = 0; index < dictionary.Count; index++)
        {
            if (keyCodec.WireEquals(dictionary.Entries[index].Key, encodedKey))
                return index;
        }
        return -1;
    }

    private static int FindElement<T>(
        byte[][] elements,
        byte[] encoded,
        ScriptCollectionCodec<T> codec)
    {
        for (int index = 0; index < elements.Length; index++)
        {
            if (codec.WireEquals(elements[index], encoded))
                return index;
        }
        return -1;
    }

    private static void RejectDuplicateElements<T>(
        byte[][] elements,
        ScriptCollectionCodec<T> codec,
        string fieldName,
        string label)
    {
        for (int left = 0; left < elements.Length; left++)
        {
            for (int right = left + 1; right < elements.Length; right++)
            {
                if (codec.WireEquals(elements[left], elements[right]))
                    throw Malformed(fieldName, $"{label} {left} and {right} are duplicates");
            }
        }
    }

    private void ReplaceSequence<T>(
        string fieldName,
        byte[] expected,
        IReadOnlyList<T> values,
        ScriptCollectionCodec<T> codec)
        => ApplyMutation(
            fieldName,
            expected,
            writer => WriteSequence(writer, values, codec));

    private void ReplaceSequence<T>(
        uint fieldId,
        string fieldName,
        byte[] expected,
        IReadOnlyList<T> values,
        ScriptCollectionCodec<T> codec)
        => ApplyMutation(
            fieldId,
            fieldName,
            expected,
            codec.RequiresReferenceContext,
            writer => WriteSequence(writer, values, codec));

    private void ReplaceSet<T>(
        string fieldName,
        byte[] expected,
        IReadOnlyList<T> values,
        ScriptCollectionCodec<T> codec)
    {
        if (!codec.RequiresReferenceContext)
        {
            T[] sorted = values.ToArray();
            Array.Sort(sorted, (left, right) =>
                codec.Encode(left).AsSpan().SequenceCompareTo(codec.Encode(right)));
            var encoded = new byte[sorted.Length][];
            for (int index = 0; index < sorted.Length; index++)
                encoded[index] = codec.Encode(sorted[index]);
            RejectDuplicateElements(encoded, codec, fieldName, "replacement set elements");
            values = sorted;
            ApplyMutation(
                fieldName,
                expected,
                writer => WriteSequence(writer, values, codec));
            return;
        }
        ApplyMutation(
            fieldName,
            expected,
            writer => WriteCanonicalReferenceSet(writer, values, codec, fieldName));
    }

    private void ReplaceSet<T>(
        uint fieldId,
        string fieldName,
        byte[] expected,
        IReadOnlyList<T> values,
        ScriptCollectionCodec<T> codec)
    {
        if (!codec.RequiresReferenceContext)
        {
            T[] sorted = values.ToArray();
            Array.Sort(sorted, (left, right) =>
                codec.Encode(left).AsSpan().SequenceCompareTo(codec.Encode(right)));
            var encoded = new byte[sorted.Length][];
            for (int index = 0; index < sorted.Length; index++)
                encoded[index] = codec.Encode(sorted[index]);
            RejectDuplicateElements(encoded, codec, fieldName, "replacement set elements");
            ApplyMutation(
                fieldId,
                fieldName,
                expected,
                requiresReferenceContext: false,
                writeReplacement: writer => WriteSequence(writer, sorted, codec));
            return;
        }
        ApplyMutation(
            fieldId,
            fieldName,
            expected,
            requiresReferenceContext: true,
            writeReplacement: writer =>
                WriteCanonicalReferenceSet(writer, values, codec, fieldName));
    }

    private void ReplaceDictionary<TKey, TValue>(
        string fieldName,
        byte[] expected,
        IReadOnlyList<DictionaryValue<TKey, TValue>> values,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => ApplyMutation(
            fieldName,
            expected,
            writer =>
            {
                WriteCount(writer, values.Count);
                foreach (DictionaryValue<TKey, TValue> entry in values)
                {
                    keyCodec.WriteDetachedValue(writer, entry.Key);
                    valueCodec.WriteDetachedValue(writer, entry.Value);
                }
            });

    private void ReplaceDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        byte[] expected,
        IReadOnlyList<DictionaryValue<TKey, TValue>> values,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => ApplyMutation(
            fieldId,
            fieldName,
            expected,
            keyCodec.RequiresReferenceContext || valueCodec.RequiresReferenceContext,
            writer =>
            {
                WriteCount(writer, values.Count);
                foreach (DictionaryValue<TKey, TValue> entry in values)
                {
                    keyCodec.WriteDetachedValue(writer, entry.Key);
                    valueCodec.WriteDetachedValue(writer, entry.Value);
                }
            });

    private static void WriteSequence<T>(
        AcaciaReferenceValueWriter writer,
        IReadOnlyList<T> values,
        ScriptCollectionCodec<T> codec)
    {
        WriteCount(writer, values.Count);
        for (int index = 0; index < values.Count; index++)
            codec.WriteDetachedValue(writer, values[index]);
    }

    private static void WriteCanonicalReferenceSet<T>(
        AcaciaReferenceValueWriter writer,
        IReadOnlyList<T> values,
        ScriptCollectionCodec<T> codec,
        string fieldName)
    {
        var encoded = new byte[values.Count][];
        for (int index = 0; index < values.Count; index++)
            encoded[index] = codec.EncodeDetachedValue(writer, values[index]);
        Array.Sort(encoded, ScriptReferenceWireEncoding.ByteArrayComparer.Instance);
        RejectDuplicateElements(
            encoded,
            codec,
            fieldName,
            "replacement set elements");

        WriteCount(writer, encoded.Length);
        for (int index = 0; index < encoded.Length; index++)
            writer.WriteSerializedBytes(encoded[index]);
    }

    private static void WriteCount(AcaciaReferenceValueWriter writer, int count)
        => writer.WriteUnmanaged(count, ScriptReferenceWireEncoding.FixedTagI32);

    private void ReplaceWithNull(string fieldName, byte[] expected)
        => ApplyMutation(fieldName, expected, writer => WriteCount(writer, -1));

    private void ReplaceWithNull(
        uint fieldId,
        string fieldName,
        byte[] expected,
        bool requiresReferenceContext)
        => ApplyMutation(
            fieldId,
            fieldName,
            expected,
            requiresReferenceContext,
            writer => WriteCount(writer, -1));

    private void ApplyMutation(
        string fieldName,
        byte[] expected,
        Action<AcaciaReferenceValueWriter> writeReplacement)
    {
        throw new InvalidOperationException(
            $"Serialized field '{fieldName}' is missing its deterministic field ID.");
    }

    private void ApplyMutation(
        uint fieldId,
        string fieldName,
        byte[] expected,
        bool requiresReferenceContext,
        Action<AcaciaReferenceValueWriter> writeReplacement)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        RequireThread();

        if (!requiresReferenceContext)
        {
            AcaciaReferenceValueWriter valueWriter =
                AcaciaReferenceValueWriter.CreateNonReference();
            writeReplacement(valueWriter);
            byte[] replacement = valueWriter.Finish();
            byte[] current = ReadPayload(
                fieldId,
                fieldName,
                resolveReferences: false);
            if (!current.AsSpan().SequenceEqual(expected))
            {
                throw new InvalidOperationException(
                    $"Serialized field '{fieldName}' changed before its non-reference patch.");
            }

            if (_scriptOwner is not null)
                _scriptOwner.OwnerCache.WriteDynamic(fieldId, replacement);
            else
                ScriptReferenceRuntime.WriteDynamicFieldBytes(
                    _referenceOwner!,
                    fieldId,
                    fieldName,
                    replacement);
            return;
        }

        (ulong entityBits, ulong requiredTableOwnerId) = GetGraphIdentity();
        var writer = new ScriptReferenceMutationWriter(entityBits, requiredTableOwnerId);
        writer.AddPatch(fieldId, fieldName, expected, writeReplacement);
        ScriptReferenceCapturedMutation mutation = writer.Finish();
        _ = _submitMutation(mutation);
    }

    private (ulong EntityBits, ulong RequiredTableOwnerId) GetGraphIdentity()
    {
        if (_scriptOwner is not null)
            return (_scriptOwner.Entity.Inner.Bits, 0);

        ReferenceAttachment attachment = _referenceOwner!.AcaciaReferenceAttachment;
        if (!attachment.IsAttached)
        {
            throw new InvalidOperationException(
                $"A reference collection can only be mutated on an attached reference object; its current state is {attachment.State}.");
        }
        return (attachment.EntityBits, attachment.TableOwnerId);
    }

    private byte[] ReadPayload(string fieldName)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireThread();
        throw new InvalidOperationException(
            $"Collection field '{fieldName}' is missing its deterministic field ID.");
    }

    private byte[] ReadPayload(
        uint fieldId,
        string fieldName,
        bool resolveReferences)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireThread();
        return _scriptOwner is not null
            ? (resolveReferences
                ? _scriptOwner.OwnerCache.DynamicReferenceField(fieldId)
                : _scriptOwner.OwnerCache.DynamicField(fieldId)).Bytes.ToArray()
            : ScriptReferenceRuntime.ReadDynamicFieldBytes(
                _referenceOwner!,
                fieldId,
                fieldName,
                resolveReferences);
    }

    private ulong GetVersion(string fieldName)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireThread();
        throw new InvalidOperationException(
            $"Collection field '{fieldName}' is missing its deterministic field ID.");
    }

    private ulong GetVersion(uint fieldId, string fieldName)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireThread();
        if (_scriptOwner is not null)
            return _scriptOwner.OwnerCache.DynamicField(fieldId).ManagedVersion;

        ReferenceAttachment attachment = _referenceOwner!.AcaciaReferenceAttachment;
        if (!attachment.IsAttached)
        {
            throw new InvalidOperationException(
                $"A reference collection version can only be read from an attached reference object; its current state is {attachment.State}.");
        }
        ScriptOwnerCache cache = ScriptOwnerCache.For(
            new ScriptOwnerKey(
                ScriptOwnerKind.Reference,
                attachment.EntityBits,
                attachment.TypeId,
                attachment.LayoutId,
                attachment.TableOwnerId,
                attachment.ReferenceId));
        ulong revision = cache.DynamicField(fieldId).ManagedVersion;
        if (_referenceOwner.AcaciaReferenceAttachment != attachment)
        {
            throw new InvalidOperationException(
                "Reference object attachment changed while reading its collection version.");
        }
        return revision;
    }

    private static int ReadCount(byte[] payload, string fieldName, out bool isNull)
    {
        if (payload.Length < sizeof(int))
            throw Malformed(fieldName, "payload is missing its count prefix");
        int count = BinaryPrimitives.ReadInt32LittleEndian(payload);
        if (count == -1)
        {
            if (payload.Length != sizeof(int))
                throw Malformed(fieldName, "null payload has trailing bytes");
            isNull = true;
            return 0;
        }
        if (count < 0)
            throw Malformed(fieldName, $"payload has invalid count {count}");
        isNull = false;
        return count;
    }

    private static T RequirePresent<T>(T collection)
        where T : IParsedCollection
    {
        if (collection.IsNull)
            throw new NullReferenceException("The serialized collection field is null.");
        return collection;
    }

    private static void RequireIndex(int index, int count)
    {
        if ((uint)index >= (uint)count)
            throw new ArgumentOutOfRangeException(nameof(index));
    }

    private static void RequireArrayIndex(int index, int count)
    {
        if ((uint)index >= (uint)count)
            throw new IndexOutOfRangeException("Array index was outside the bounds of the serialized reference array.");
    }

    private static ParsedSequence RequirePresentArray(
        ParsedSequence array,
        string fieldName)
    {
        if (array.IsNull)
            throw new NullReferenceException($"Array field '{fieldName}' is null.");
        return array;
    }

    private static InvalidOperationException Malformed(
        string fieldName,
        string detail,
        Exception? inner = null)
        => new($"Serialized collection field '{fieldName}' is malformed: {detail}.", inner);

    private interface IParsedCollection
    {
        bool IsNull { get; }
    }

    private sealed record ParsedSequence(
        byte[] Payload,
        bool IsNull,
        byte[][] Elements,
        int[] WireOffsets) : IParsedCollection
    {
        internal int Count => Elements.Length;
    }

    private sealed record ParsedDictionary(
        byte[] Payload,
        bool IsNull,
        ParsedDictionaryEntry[] Entries) : IParsedCollection
    {
        internal int Count => Entries.Length;
    }

    private sealed record ParsedDictionaryEntry(
        byte[] Key,
        int KeyWireOffset,
        byte[] Value,
        int ValueWireOffset);

    private sealed record DictionaryValue<TKey, TValue>(
        TKey Key,
        TValue Value,
        byte[] EncodedKey)
        where TKey : notnull;
}
