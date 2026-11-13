using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal sealed partial class ScriptReferenceCollectionStorageBackend {

    internal void ReplaceWholeDictionary<TKey, TValue>(
        string fieldName,
        Dictionary<TKey, TValue>? values,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        ParsedDictionary current = ParseDictionary(fieldName, keyCodec, valueCodec);
        if (values is null)
        {
            ReplaceWithNull(fieldName, current.Payload);
            return;
        }
        ScriptCollectionComparer.RequireSupported(values.Comparer, nameof(values));
        var replacement = new List<DictionaryValue<TKey, TValue>>(values.Count);
        foreach ((TKey key, TValue value) in values)
        {
            byte[] encodedKey = EncodeDictionaryKey(keyCodec, key);
            replacement.Add(new DictionaryValue<TKey, TValue>(key, value, encodedKey));
        }
        replacement.Sort(static (left, right) =>
            left.EncodedKey.AsSpan().SequenceCompareTo(right.EncodedKey));
        for (int left = 0; left < replacement.Count; left++)
        {
            for (int right = left + 1; right < replacement.Count; right++)
            {
                if (keyCodec.WireEquals(
                        replacement[left].EncodedKey,
                        replacement[right].EncodedKey))
                {
                    throw new InvalidOperationException(
                        $"Dictionary field '{fieldName}' contains duplicate serialized keys.");
                }
            }
        }
        ReplaceDictionary(fieldName, current.Payload, replacement, keyCodec, valueCodec);
    }

    internal void ReplaceWholeDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        Dictionary<TKey, TValue>? values,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        ParsedDictionary current = ParseDictionary(fieldId, fieldName, keyCodec, valueCodec);
        if (values is null)
        {
            ReplaceWithNull(
                fieldId,
                fieldName,
                current.Payload,
                keyCodec.RequiresReferenceContext || valueCodec.RequiresReferenceContext);
            return;
        }
        ScriptCollectionComparer.RequireSupported(values.Comparer, nameof(values));
        var replacement = new List<DictionaryValue<TKey, TValue>>(values.Count);
        foreach ((TKey key, TValue value) in values)
        {
            byte[] encodedKey = EncodeDictionaryKey(keyCodec, key);
            replacement.Add(new DictionaryValue<TKey, TValue>(key, value, encodedKey));
        }
        replacement.Sort(static (left, right) =>
            left.EncodedKey.AsSpan().SequenceCompareTo(right.EncodedKey));
        for (int left = 0; left < replacement.Count; left++)
        {
            for (int right = left + 1; right < replacement.Count; right++)
            {
                if (keyCodec.WireEquals(
                        replacement[left].EncodedKey,
                        replacement[right].EncodedKey))
                {
                    throw new InvalidOperationException(
                        $"Dictionary field '{fieldName}' contains duplicate serialized keys.");
                }
            }
        }
        ReplaceDictionary(fieldId, fieldName, current.Payload, replacement, keyCodec, valueCodec);
    }

    internal void ReplaceWholeSet<T>(
        string fieldName,
        HashSet<T>? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSet(fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(fieldName, current.Payload);
            return;
        }
        ScriptCollectionComparer.RequireSupported(values.Comparer, nameof(values));
        ReplaceSet(fieldName, current.Payload, values.ToArray(), codec);
    }

    internal void ReplaceWholeSet<T>(
        uint fieldId,
        string fieldName,
        HashSet<T>? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSet(fieldId, fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(
                fieldId,
                fieldName,
                current.Payload,
                codec.RequiresReferenceContext);
            return;
        }
        ScriptCollectionComparer.RequireSupported(values.Comparer, nameof(values));
        ReplaceSet(fieldId, fieldName, current.Payload, values.ToArray(), codec);
    }

    public void RequireThread()
    {
        if (_scriptOwner is not null)
        {
            _scriptOwner.RequireCollectionThread();
            return;
        }
        if (!ScriptThread.IsCurrent)
        {
            throw new InvalidOperationException(
                "Script reference collections may only be accessed on the engine's script thread.");
        }
    }

    public ulong GetListVersion(uint fieldId, string fieldName) => GetVersion(fieldId, fieldName);

    public int GetListCount<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec)
        => RequirePresent(ParseSequence(fieldId, fieldName, codec)).Count;

    public bool IsListNull<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec)
        => ParseSequence(fieldId, fieldName, codec).IsNull;

    public T GetListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence sequence = RequirePresent(ParseSequence(fieldId, fieldName, codec));
        RequireIndex(index, sequence.Count);
        return Decode(
            codec,
            sequence.Elements[index],
            fieldId,
            sequence.WireOffsets[index],
            fieldName,
            ReferenceFieldRole.DynamicElement);
    }

    public void SetListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence sequence = RequirePresent(ParseSequence(fieldId, fieldName, codec));
        RequireIndex(index, sequence.Count);
        T[] values = DecodeSequence(
            sequence,
            codec,
            fieldId,
            fieldName,
            ReferenceFieldRole.DynamicElement);
        values[index] = value;
        ReplaceSequence(fieldId, fieldName, sequence.Payload, values, codec);
    }

    public void InsertListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence sequence = RequirePresent(ParseSequence(fieldId, fieldName, codec));
        int insertionIndex = index == -1 ? sequence.Count : index;
        if ((uint)insertionIndex > (uint)sequence.Count)
            throw new ArgumentOutOfRangeException(nameof(index));

        T[] current = DecodeSequence(
            sequence,
            codec,
            fieldId,
            fieldName,
            ReferenceFieldRole.DynamicElement);
        var values = new T[checked(current.Length + 1)];
        Array.Copy(current, 0, values, 0, insertionIndex);
        values[insertionIndex] = value;
        Array.Copy(current, insertionIndex, values, insertionIndex + 1, current.Length - insertionIndex);
        ReplaceSequence(fieldId, fieldName, sequence.Payload, values, codec);
    }

    public void RemoveListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence sequence = RequirePresent(ParseSequence(fieldId, fieldName, codec));
        RequireIndex(index, sequence.Count);
        T[] current = DecodeSequence(
            sequence,
            codec,
            fieldId,
            fieldName,
            ReferenceFieldRole.DynamicElement);
        var values = new T[current.Length - 1];
        Array.Copy(current, 0, values, 0, index);
        Array.Copy(current, index + 1, values, index, current.Length - index - 1);
        ReplaceSequence(fieldId, fieldName, sequence.Payload, values, codec);
    }

    public void ReplaceList<T>(
        uint fieldId,
        string fieldName,
        T[] values,
        ScriptCollectionCodec<T> codec)
    {
        ArgumentNullException.ThrowIfNull(values);
        ParsedSequence current = ParseSequence(fieldId, fieldName, codec);
        ReplaceSequence(fieldId, fieldName, current.Payload, values, codec);
    }

    public ulong GetHashCollectionVersion(uint fieldId, string fieldName) => GetVersion(fieldId, fieldName);

    public int GetDictionaryCount<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => RequirePresent(ParseDictionary(fieldId, fieldName, keyCodec, valueCodec)).Count;

    public bool IsDictionaryNull<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => ParseDictionary(fieldId, fieldName, keyCodec, valueCodec).IsNull;

    public bool TryGetDictionaryValue<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        out TValue value)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldId, fieldName, keyCodec, valueCodec));
        byte[] encodedKey = EncodeDictionaryKey(keyCodec, key);
        int index = FindDictionaryKey(dictionary, encodedKey, keyCodec);
        if (index < 0)
        {
            value = default!;
            return false;
        }

        value = Decode(
            valueCodec,
            dictionary.Entries[index].Value,
            fieldId,
            dictionary.Entries[index].ValueWireOffset,
            fieldName,
            ReferenceFieldRole.DynamicValue);
        return true;
    }

    public DictionaryWriteResult UpsertDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        TValue value,
        bool addOnly)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldId, fieldName, keyCodec, valueCodec));
        byte[] encodedKey = EncodeDictionaryKey(keyCodec, key);
        int existingIndex = FindDictionaryKey(dictionary, encodedKey, keyCodec);
        if (existingIndex >= 0 && addOnly)
            return DictionaryWriteResult.AlreadyExists;

        List<DictionaryValue<TKey, TValue>> values = DecodeDictionary(
            dictionary,
            keyCodec,
            valueCodec,
            fieldId,
            fieldName);
        if (existingIndex >= 0)
        {
            DictionaryValue<TKey, TValue> existing = values[existingIndex];
            values[existingIndex] = existing with { Value = value };
        }
        else
        {
            values.Add(new DictionaryValue<TKey, TValue>(key, value, encodedKey));
            values.Sort(static (left, right) => left.EncodedKey.AsSpan().SequenceCompareTo(right.EncodedKey));
        }

        ReplaceDictionary(fieldId, fieldName, dictionary.Payload, values, keyCodec, valueCodec);
        return existingIndex >= 0 ? DictionaryWriteResult.Replaced : DictionaryWriteResult.Inserted;
    }

    public bool RemoveDictionaryValue<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldId, fieldName, keyCodec, valueCodec));
        byte[] encodedKey = EncodeDictionaryKey(keyCodec, key);
        int existingIndex = FindDictionaryKey(dictionary, encodedKey, keyCodec);
        if (existingIndex < 0)
            return false;

        List<DictionaryValue<TKey, TValue>> values = DecodeDictionary(
            dictionary,
            keyCodec,
            valueCodec,
            fieldId,
            fieldName);
        values.RemoveAt(existingIndex);
        ReplaceDictionary(fieldId, fieldName, dictionary.Payload, values, keyCodec, valueCodec);
        return true;
    }

    public KeyValuePair<TKey, TValue> GetDictionaryEntry<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        int index)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldId, fieldName, keyCodec, valueCodec));
        RequireIndex(index, dictionary.Count);
        ParsedDictionaryEntry entry = dictionary.Entries[index];
        return new KeyValuePair<TKey, TValue>(
            keyCodec.Decode(entry.Key),
            Decode(
                valueCodec,
                entry.Value,
                fieldId,
                entry.ValueWireOffset,
                fieldName,
                ReferenceFieldRole.DynamicValue));
    }

    public void ClearDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldId, fieldName, keyCodec, valueCodec));
        ReplaceDictionary(
            fieldId,
            fieldName,
            dictionary.Payload,
            Array.Empty<DictionaryValue<TKey, TValue>>(),
            keyCodec,
            valueCodec);
    }

    public int GetHashSetCount<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
        => RequirePresent(ParseSet(fieldId, fieldName, codec)).Count;

    public bool IsHashSetNull<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
        => ParseSet(fieldId, fieldName, codec).IsNull;

    public bool HashSetContains<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldId, fieldName, codec));
        return FindSetElement(set, codec, fieldId, fieldName, element) >= 0;
    }

    public bool AddHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldId, fieldName, codec));
        if (FindSetElement(set, codec, fieldId, fieldName, element) >= 0)
            return false;

        T[] current = DecodeSequence(
            set,
            codec,
            fieldId,
            fieldName,
            ReferenceFieldRole.DynamicElement);
        var values = new T[checked(current.Length + 1)];
        current.CopyTo(values, 0);
        values[^1] = element;
        ReplaceSet(fieldId, fieldName, set.Payload, values, codec);
        return true;
    }

    public bool RemoveHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldId, fieldName, codec));
        int index = FindSetElement(set, codec, fieldId, fieldName, element);
        if (index < 0)
            return false;

        T[] current = DecodeSequence(
            set,
            codec,
            fieldId,
            fieldName,
            ReferenceFieldRole.DynamicElement);
        var values = new T[current.Length - 1];
        Array.Copy(current, 0, values, 0, index);
        Array.Copy(current, index + 1, values, index, current.Length - index - 1);
        ReplaceSet(fieldId, fieldName, set.Payload, values, codec);
        return true;
    }

    public T GetHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        int index)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldId, fieldName, codec));
        RequireIndex(index, set.Count);
        return Decode(
            codec,
            set.Elements[index],
            fieldId,
            set.WireOffsets[index],
            fieldName,
            ReferenceFieldRole.DynamicElement);
    }
}
