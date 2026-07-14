using System.Buffers.Binary;
using System.Runtime.CompilerServices;

namespace Acacia.Engine;

internal sealed class ScriptReferenceCollectionStorageBackend : IScriptCollectionStorageBackend
{
    private static readonly ConditionalWeakTable<AcaciaScript, ScriptReferenceCollectionStorageBackend>
        ScriptBackends = new();
    private static readonly ConditionalWeakTable<IAcaciaReferenceObject, ScriptReferenceCollectionStorageBackend>
        ReferenceBackends = new();

    private readonly AcaciaScript? _scriptOwner;
    private readonly IAcaciaReferenceObject? _referenceOwner;
    private readonly Func<ScriptReferenceCapturedMutation, ulong> _submitMutation;

    private ScriptReferenceCollectionStorageBackend(
        AcaciaScript scriptOwner,
        Func<ScriptReferenceCapturedMutation, ulong> submitMutation)
    {
        _scriptOwner = scriptOwner;
        _submitMutation = submitMutation;
    }

    private ScriptReferenceCollectionStorageBackend(
        IAcaciaReferenceObject referenceOwner,
        Func<ScriptReferenceCapturedMutation, ulong> submitMutation)
    {
        _referenceOwner = referenceOwner;
        _submitMutation = submitMutation;
    }

    internal static ScriptReferenceCollectionStorageBackend For(AcaciaScript owner)
    {
        ArgumentNullException.ThrowIfNull(owner);
        return ScriptBackends.GetValue(
            owner,
            static key => new ScriptReferenceCollectionStorageBackend(
                key,
                mutation => ScriptReferenceRuntime.SubmitCapturedMutation(key, mutation)));
    }

    internal static ScriptReferenceCollectionStorageBackend For(IAcaciaReferenceObject owner)
    {
        ArgumentNullException.ThrowIfNull(owner);
        return ReferenceBackends.GetValue(
            owner,
            static key => new ScriptReferenceCollectionStorageBackend(
                key,
                mutation => ScriptReferenceRuntime.SubmitCapturedMutation(key, mutation)));
    }

    internal static ScriptReferenceCollectionStorageBackend ForTests(
        IAcaciaReferenceObject owner,
        Func<ScriptReferenceCapturedMutation, ulong> submitMutation)
    {
        ArgumentNullException.ThrowIfNull(owner);
        ArgumentNullException.ThrowIfNull(submitMutation);
        return new ScriptReferenceCollectionStorageBackend(owner, submitMutation);
    }

    internal static ScriptReferenceCollectionStorageBackend ForTests(
        AcaciaScript owner,
        Func<ScriptReferenceCapturedMutation, ulong> submitMutation)
    {
        ArgumentNullException.ThrowIfNull(owner);
        ArgumentNullException.ThrowIfNull(submitMutation);
        return new ScriptReferenceCollectionStorageBackend(owner, submitMutation);
    }

    internal int ReadReferenceArrayLength<T>(uint fieldId, string fieldName)
        where T : class
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
        return ReadArrayLength(fieldId, fieldName, codec);
    }

    internal T? ReadReferenceArrayElement<T>(uint fieldId, string fieldName, int index)
        where T : class
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
        return ReadArrayElement(fieldId, fieldName, index, codec);
    }

    internal void WriteReferenceArrayElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T? value)
        where T : class
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
        WriteArrayElement<T>(fieldId, fieldName, index, value!, codec);
    }

    internal void ReplaceWholeReferenceArray<T>(uint fieldId, string fieldName, T[]? values)
        where T : class
        => ReplaceWholeArray(fieldId, fieldName, values, ScriptCollectionCodec<T>.CreateReferenceRid());

    internal int ReadArrayLength<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
        => RequirePresentArray(ParseSequence(fieldId, fieldName, codec), fieldName).Count;

    internal T ReadArrayElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence array = RequirePresentArray(ParseSequence(fieldId, fieldName, codec), fieldName);
        RequireArrayIndex(index, array.Count);
        return Decode(
            codec,
            array.Elements[index],
            fieldId,
            array.WireOffsets[index],
            fieldName,
            ReferenceFieldRole.DynamicElement);
    }

    internal void WriteArrayElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence array = RequirePresentArray(ParseSequence(fieldId, fieldName, codec), fieldName);
        RequireArrayIndex(index, array.Count);
        T[] values = DecodeSequence(
            array,
            codec,
            fieldId,
            fieldName,
            ReferenceFieldRole.DynamicElement);
        values[index] = value!;
        ReplaceSequence(fieldId, fieldName, array.Payload, values, codec);
    }

    internal void ReplaceWholeArray<T>(
        uint fieldId,
        string fieldName,
        T[]? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldId, fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(
                fieldId,
                fieldName,
                current.Payload,
                codec.RequiresReferenceContext);
            return;
        }
        ReplaceSequence(fieldId, fieldName, current.Payload, values, codec);
    }

    internal T ReadDynamicValue<T>(string fieldName, ScriptCollectionCodec<T> codec)
    {
        byte[] payload = ReadPayload(fieldName);
        int length;
        try
        {
            length = codec.GetStandaloneLength(payload);
        }
        catch (Exception error) when (error is InvalidOperationException or OverflowException)
        {
            throw Malformed(fieldName, "dynamic value payload is invalid", error);
        }
        if (length != payload.Length)
            throw Malformed(fieldName, "dynamic value payload contains trailing bytes");
        return Decode(codec, payload, fieldName, ReferenceFieldRole.DynamicValue);
    }

    internal T ReadDynamicValue<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        byte[] payload = ReadPayload(
            fieldId,
            fieldName,
            codec.RequiresReferenceContext);
        int length;
        try
        {
            length = codec.GetStandaloneLength(payload);
        }
        catch (Exception error) when (error is InvalidOperationException or OverflowException)
        {
            throw Malformed(fieldName, "dynamic value payload is invalid", error);
        }
        if (length != payload.Length)
            throw Malformed(fieldName, "dynamic value payload contains trailing bytes");
        return Decode(
            codec,
            payload,
            fieldId,
            wireOffset: 0,
            fieldName,
            ReferenceFieldRole.DynamicValue);
    }

    internal void WriteDynamicValue<T>(
        string fieldName,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        byte[] current = ReadPayload(fieldName);
        ApplyMutation(fieldName, current, writer => codec.WriteDetachedValue(writer, value));
    }

    internal void WriteDynamicValue<T>(
        uint fieldId,
        string fieldName,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        byte[] current = ReadPayload(
            fieldId,
            fieldName,
            codec.RequiresReferenceContext);
        ApplyMutation(
            fieldId,
            fieldName,
            current,
            codec.RequiresReferenceContext,
            writer => codec.WriteDetachedValue(writer, value));
    }

    internal int ReadArrayLength<T>(string fieldName, ScriptCollectionCodec<T> codec)
        => RequirePresentArray(ParseSequence(fieldName, codec), fieldName).Count;

    internal T ReadArrayElement<T>(
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence array = RequirePresentArray(ParseSequence(fieldName, codec), fieldName);
        RequireArrayIndex(index, array.Count);
        return Decode(codec, array.Elements[index], fieldName, ReferenceFieldRole.DynamicElement);
    }

    internal void WriteArrayElement<T>(
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence array = RequirePresentArray(ParseSequence(fieldName, codec), fieldName);
        RequireArrayIndex(index, array.Count);
        T[] values = DecodeSequence(array, codec, fieldName, ReferenceFieldRole.DynamicElement);
        values[index] = value!;
        ReplaceSequence(fieldName, array.Payload, values, codec);
    }

    internal void ReplaceWholeArray<T>(
        string fieldName,
        T[]? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(fieldName, current.Payload);
            return;
        }
        ReplaceSequence(fieldName, current.Payload, values, codec);
    }

    internal T[]? ReadWholeArray<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldName, codec);
        return current.IsNull
            ? null
            : DecodeSequence(
                current,
                codec,
                fieldName,
                ReferenceFieldRole.DynamicElement);
    }

    internal T[]? ReadWholeArray<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldId, fieldName, codec);
        return current.IsNull
            ? null
            : DecodeSequence(
                current,
                codec,
                fieldId,
                fieldName,
                ReferenceFieldRole.DynamicElement);
    }

    internal List<T>? ReadWholeList<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        T[]? values = ReadWholeArray(fieldName, codec);
        return values is null ? null : new List<T>(values);
    }

    internal List<T>? ReadWholeList<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        T[]? values = ReadWholeArray(fieldId, fieldName, codec);
        return values is null ? null : new List<T>(values);
    }

    internal Dictionary<TKey, TValue>? ReadWholeDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        ParsedDictionary current = ParseDictionary(fieldName, keyCodec, valueCodec);
        if (current.IsNull)
            return null;
        var result = new Dictionary<TKey, TValue>(
            current.Count,
            keyCodec.Comparer);
        foreach (ParsedDictionaryEntry entry in current.Entries)
        {
            result.Add(
                keyCodec.Decode(entry.Key),
                Decode(
                    valueCodec,
                    entry.Value,
                    fieldName,
                    ReferenceFieldRole.DynamicValue));
        }
        return result;
    }

    internal Dictionary<TKey, TValue>? ReadWholeDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        ParsedDictionary current = ParseDictionary(fieldId, fieldName, keyCodec, valueCodec);
        if (current.IsNull)
            return null;
        var result = new Dictionary<TKey, TValue>(
            current.Count,
            keyCodec.Comparer);
        foreach (ParsedDictionaryEntry entry in current.Entries)
        {
            result.Add(
                keyCodec.Decode(entry.Key),
                Decode(
                    valueCodec,
                    entry.Value,
                    fieldId,
                    entry.ValueWireOffset,
                    fieldName,
                    ReferenceFieldRole.DynamicValue));
        }
        return result;
    }

    internal HashSet<T>? ReadWholeSet<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSet(fieldName, codec);
        if (current.IsNull)
            return null;
        var result = new HashSet<T>(codec.Comparer);
        foreach (byte[] element in current.Elements)
        {
            if (!result.Add(Decode(
                    codec,
                    element,
                    fieldName,
                    ReferenceFieldRole.DynamicElement)))
            {
                throw Malformed(fieldName, "set elements are duplicates after managed resolution");
            }
        }
        return result;
    }

    internal HashSet<T>? ReadWholeSet<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSet(fieldId, fieldName, codec);
        if (current.IsNull)
            return null;
        var result = new HashSet<T>(codec.Comparer);
        for (int index = 0; index < current.Elements.Length; index++)
        {
            if (!result.Add(Decode(
                    codec,
                    current.Elements[index],
                    fieldId,
                    current.WireOffsets[index],
                    fieldName,
                    ReferenceFieldRole.DynamicElement)))
            {
                throw Malformed(fieldName, "set elements are duplicates after managed resolution");
            }
        }
        return result;
    }

    internal void ReplaceWholeList<T>(
        string fieldName,
        IReadOnlyList<T>? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(fieldName, current.Payload);
            return;
        }
        ReplaceSequence(fieldName, current.Payload, values, codec);
    }

    internal void ReplaceWholeList<T>(
        uint fieldId,
        string fieldName,
        IReadOnlyList<T>? values,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence current = ParseSequence(fieldId, fieldName, codec);
        if (values is null)
        {
            ReplaceWithNull(
                fieldId,
                fieldName,
                current.Payload,
                codec.RequiresReferenceContext);
            return;
        }
        ReplaceSequence(fieldId, fieldName, current.Payload, values, codec);
    }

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
        if (resolved is T typed)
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
