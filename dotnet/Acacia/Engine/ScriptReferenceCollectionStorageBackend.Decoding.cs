using System.Buffers.Binary;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal sealed partial class ScriptReferenceCollectionStorageBackend {

    public void ClearHashSet<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldId, fieldName, codec));
        ReplaceSet(fieldId, fieldName, set.Payload, Array.Empty<T>(), codec);
    }

    private ParsedSequence ParseSequence<T>(string fieldName, ScriptCollectionCodec<T> codec)
        => ParseSequencePayload(ReadPayload(fieldName), fieldName, codec);

    private ParsedSequence ParseSequence<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
        => ParseSequencePayload(
            ReadPayload(fieldId, fieldName, codec.RequiresReferenceContext),
            fieldName,
            codec);

    private ParsedSequence ParseSet<T>(string fieldName, ScriptCollectionCodec<T> codec)
    {
        ParsedSequence set = ParseSequencePayload(ReadPayload(fieldName), fieldName, codec);
        if (!set.IsNull)
            RejectDuplicateElements(set.Elements, codec, fieldName, "set elements");
        return set;
    }

    private ParsedSequence ParseSet<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence set = ParseSequencePayload(
            ReadPayload(fieldId, fieldName, codec.RequiresReferenceContext),
            fieldName,
            codec);
        if (!set.IsNull)
            RejectDuplicateElements(set.Elements, codec, fieldName, "set elements");
        return set;
    }

    private static ParsedSequence ParseSequencePayload<T>(
        byte[] payload,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ArgumentNullException.ThrowIfNull(codec);
        int count = ReadCount(payload, fieldName, out bool isNull);
        if (isNull)
            return new ParsedSequence(
                payload,
                IsNull: true,
                Elements: Array.Empty<byte[]>(),
                WireOffsets: Array.Empty<int>());
        if (count > payload.Length - sizeof(int))
            throw Malformed(fieldName, $"count {count} cannot fit in {payload.Length} bytes");

        var elements = new byte[count][];
        var wireOffsets = new int[count];
        int offset = sizeof(int);
        for (int index = 0; index < count; index++)
        {
            wireOffsets[index] = offset;
            int length;
            try
            {
                length = codec.GetStandaloneLength(payload.AsSpan(offset));
            }
            catch (Exception error) when (error is InvalidOperationException or OverflowException)
            {
                throw Malformed(fieldName, $"element {index} is invalid", error);
            }
            byte[] element = payload.AsSpan(offset, length).ToArray();
            elements[index] = element;
            offset = checked(offset + length);
        }
        if (offset != payload.Length)
            throw Malformed(fieldName, $"payload has {payload.Length - offset} trailing bytes");
        return new ParsedSequence(payload, IsNull: false, elements, wireOffsets);
    }

    private static ParsedDictionary ParseDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        byte[] payload)
        where TKey : notnull
    {
        if (keyCodec.RequiresReferenceContext)
        {
            throw new InvalidOperationException(
                $"Dictionary field '{fieldName}' cannot use a serialized reference as its key.");
        }
        int count = ReadCount(payload, fieldName, out bool isNull);
        if (isNull)
            return new ParsedDictionary(
                payload,
                IsNull: true,
                Entries: Array.Empty<ParsedDictionaryEntry>());
        if (count > (payload.Length - sizeof(int)) / 2)
            throw Malformed(fieldName, $"count {count} cannot fit in {payload.Length} bytes");

        var entries = new ParsedDictionaryEntry[count];
        int offset = sizeof(int);
        for (int index = 0; index < count; index++)
        {
            byte[] key = ReadElement(
                payload,
                ref offset,
                keyCodec,
                fieldName,
                index,
                "key",
                out int keyOffset);
            if (keyCodec.IsString && BinaryPrimitives.ReadInt32LittleEndian(key) == -1)
                throw Malformed(fieldName, $"dictionary entry {index} has a null string key");
            byte[] value = ReadElement(
                payload,
                ref offset,
                valueCodec,
                fieldName,
                index,
                "value",
                out int valueOffset);
            entries[index] = new ParsedDictionaryEntry(
                key,
                keyOffset,
                value,
                valueOffset);
        }
        if (offset != payload.Length)
            throw Malformed(fieldName, $"payload has {payload.Length - offset} trailing bytes");
        for (int left = 0; left < entries.Length; left++)
        {
            for (int right = left + 1; right < entries.Length; right++)
            {
                if (keyCodec.WireEquals(entries[left].Key, entries[right].Key))
                    throw Malformed(fieldName, $"dictionary entries {left} and {right} have duplicate keys");
            }
        }
        return new ParsedDictionary(payload, IsNull: false, entries);
    }

    private ParsedDictionary ParseDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => ParseDictionary(fieldName, keyCodec, valueCodec, ReadPayload(fieldName));

    private ParsedDictionary ParseDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => ParseDictionary(
            fieldName,
            keyCodec,
            valueCodec,
            ReadPayload(
                fieldId,
                fieldName,
                keyCodec.RequiresReferenceContext || valueCodec.RequiresReferenceContext));

    private static byte[] ReadElement<T>(
        byte[] payload,
        ref int offset,
        ScriptCollectionCodec<T> codec,
        string fieldName,
        int index,
        string role,
        out int wireOffset)
    {
        wireOffset = offset;
        int length;
        try
        {
            length = codec.GetStandaloneLength(payload.AsSpan(offset));
        }
        catch (Exception error) when (error is InvalidOperationException or OverflowException)
        {
            throw Malformed(fieldName, $"entry {index} {role} is invalid", error);
        }
        byte[] result = payload.AsSpan(offset, length).ToArray();
        offset = checked(offset + length);
        return result;
    }

    private T Decode<T>(
        ScriptCollectionCodec<T> codec,
        byte[] bytes,
        string fieldName,
        ReferenceFieldRole role)
        => Decode(codec, bytes, fieldId: 0, wireOffset: 0, fieldName, role);

    private T Decode<T>(
        ScriptCollectionCodec<T> codec,
        byte[] bytes,
        uint fieldId,
        int wireOffset,
        string fieldName,
        ReferenceFieldRole role)
    {
        if (!codec.RequiresReferenceContext)
            return codec.Decode(bytes);
        if (fieldId == 0)
        {
            throw new InvalidOperationException(
                $"RID-bearing collection field '{fieldName}' is missing its deterministic field ID.");
        }
        if (wireOffset < 0)
            throw new ArgumentOutOfRangeException(nameof(wireOffset));

        if (!codec.IsReferenceRid)
        {
            int nextWireOffset = wireOffset;
            int endWireOffset = checked(wireOffset + bytes.Length);
            return codec.Decode(
                bytes,
                (aggregatePath, referenceId) =>
                {
                    IAcaciaReferenceObject? resolved = ResolveNext(
                        fieldId,
                        fieldName,
                        role,
                        aggregatePath,
                        referenceId,
                        nextWireOffset,
                        endWireOffset,
                        out int resolvedOffset);
                    nextWireOffset = checked(resolvedOffset + 1);
                    return resolved;
                });
        }

        ulong referenceId = BinaryPrimitives.ReadUInt64LittleEndian(bytes);
        IAcaciaReferenceObject? resolved = ResolveExact(
            fieldId,
            fieldName,
            role,
            aggregatePath: null,
            referenceId,
            checked((uint)wireOffset));
        if (resolved is null)
            return default!;
        if (ScriptReferenceRuntime.ReadReferenceValue(resolved) is T typed)
            return typed;
        throw new InvalidOperationException(
            $"Native reference contract validation returned an object incompatible with collection field '{fieldName}'.");
    }

    private IAcaciaReferenceObject? ResolveNext(
        uint fieldId,
        string fieldName,
        ReferenceFieldRole role,
        string? aggregatePath,
        ulong referenceId,
        int startWireOffset,
        int endWireOffset,
        out int resolvedOffset)
    {
        ScriptOwnerCache cache = SourceCache();
        ScriptResolvedReferenceRole resolvedRole = ToResolvedRole(role);
        for (int offset = startWireOffset; offset < endWireOffset; offset++)
        {
            bool found = cache.TryGetResolvedReference(
                    fieldId,
                    resolvedRole,
                    checked((uint)offset),
                    out ScriptResolvedReferenceValue? resolvedValue,
                    out ScriptOwnerCache resolvedCache);
            cache = resolvedCache;
            if (!found)
                continue;
            if (resolvedValue!.Record.ReferenceId != referenceId)
                continue;
            resolvedOffset = offset;
            return ResolveValue(
                cache,
                fieldName,
                role,
                aggregatePath,
                referenceId,
                resolvedValue);
        }
        throw new InvalidDataException(
            $"FETCH omitted resolved-reference metadata for aggregate path '{aggregatePath}' in field '{fieldName}'.");
    }

    private IAcaciaReferenceObject? ResolveExact(
        uint fieldId,
        string fieldName,
        ReferenceFieldRole role,
        string? aggregatePath,
        ulong referenceId,
        uint wireOffset)
    {
        ScriptOwnerCache cache = SourceCache();
        if (!cache.TryGetResolvedReference(
                fieldId,
                ToResolvedRole(role),
                wireOffset,
                out ScriptResolvedReferenceValue? resolvedValue,
                out ScriptOwnerCache resolvedCache))
        {
            throw new InvalidDataException(
                $"FETCH omitted resolved-reference metadata at byte {wireOffset} for field '{fieldName}'.");
        }
        return ResolveValue(
            resolvedCache,
            fieldName,
            role,
            aggregatePath,
            referenceId,
            resolvedValue!);
    }

    private static IAcaciaReferenceObject? ResolveValue(
        ScriptOwnerCache cache,
        string fieldName,
        ReferenceFieldRole role,
        string? aggregatePath,
        ulong referenceId,
        ScriptResolvedReferenceValue resolvedValue)
    {
        if (resolvedValue.Record.ReferenceId != referenceId)
        {
            throw new InvalidDataException(
                $"Resolved-reference metadata disagrees with RID {referenceId} for field '{fieldName}' role {role} path '{aggregatePath}'.");
        }
        return ScriptReferenceHandleRegistry.Resolve(
            cache,
            resolvedValue,
            ScriptReferenceRuntime.Create);
    }

    private ScriptOwnerCache SourceCache()
    {
        if (_scriptOwner is not null)
            return _scriptOwner.OwnerCache;
        ReferenceAttachment attachment = _referenceOwner!.AcaciaReferenceAttachment;
        if (!attachment.IsAttached)
        {
            throw new InvalidOperationException(
                $"A reference collection can only be resolved on an attached reference object; its current state is {attachment.State}.");
        }
        return ScriptOwnerCache.For(new ScriptOwnerKey(
            ScriptOwnerKind.Reference,
            attachment.EntityBits,
            attachment.TypeId,
            attachment.LayoutId,
            attachment.TableOwnerId,
            attachment.ReferenceId));
    }

    private static ScriptResolvedReferenceRole ToResolvedRole(ReferenceFieldRole role) => role switch
    {
        ReferenceFieldRole.Fixed => ScriptResolvedReferenceRole.Fixed,
        ReferenceFieldRole.DynamicElement => ScriptResolvedReferenceRole.DynamicElement,
        ReferenceFieldRole.DynamicValue => ScriptResolvedReferenceRole.DynamicValue,
        _ => throw new ArgumentOutOfRangeException(nameof(role)),
    };

    private T[] DecodeSequence<T>(
        ParsedSequence sequence,
        ScriptCollectionCodec<T> codec,
        string fieldName,
        ReferenceFieldRole role)
    {
        var values = new T[sequence.Count];
        for (int index = 0; index < values.Length; index++)
            values[index] = Decode(codec, sequence.Elements[index], fieldName, role);
        return values;
    }

    private T[] DecodeSequence<T>(
        ParsedSequence sequence,
        ScriptCollectionCodec<T> codec,
        uint fieldId,
        string fieldName,
        ReferenceFieldRole role)
    {
        var values = new T[sequence.Count];
        for (int index = 0; index < values.Length; index++)
        {
            values[index] = Decode(
                codec,
                sequence.Elements[index],
                fieldId,
                sequence.WireOffsets[index],
                fieldName,
                role);
        }
        return values;
    }

    private static byte[] EncodeDictionaryKey<TKey>(ScriptCollectionCodec<TKey> codec, TKey key)
        where TKey : notnull
    {
        if (key is null)
            throw new ArgumentNullException(nameof(key));
        if (codec.RequiresReferenceContext)
            throw new InvalidOperationException("Serialized references cannot appear in dictionary keys.");
        return codec.Encode(key);
    }

    private List<DictionaryValue<TKey, TValue>> DecodeDictionary<TKey, TValue>(
        ParsedDictionary dictionary,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        uint fieldId,
        string fieldName)
        where TKey : notnull
    {
        var values = new List<DictionaryValue<TKey, TValue>>(dictionary.Count);
        foreach (ParsedDictionaryEntry entry in dictionary.Entries)
        {
            values.Add(new DictionaryValue<TKey, TValue>(
                keyCodec.Decode(entry.Key),
                Decode(
                    valueCodec,
                    entry.Value,
                    fieldId,
                    entry.ValueWireOffset,
                    fieldName,
                    ReferenceFieldRole.DynamicValue),
                entry.Key));
        }
        return values;
    }

    private int FindSetElement<T>(
        ParsedSequence set,
        ScriptCollectionCodec<T> codec,
        uint fieldId,
        string fieldName,
        T element)
    {
        if (!codec.RequiresReferenceContext)
        {
            byte[] encoded = codec.Encode(element);
            return FindElement(set.Elements, encoded, codec);
        }

        IEqualityComparer<T> comparer = codec.Comparer;
        _ = comparer.GetHashCode(element!);
        for (int index = 0; index < set.Count; index++)
        {
            T current = Decode(
                codec,
                set.Elements[index],
                fieldId,
                set.WireOffsets[index],
                fieldName,
                ReferenceFieldRole.DynamicElement);
            if (comparer.Equals(current, element))
                return index;
        }
        return -1;
    }
}
