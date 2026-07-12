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

    internal int ReadReferenceArrayLength<T>(string fieldName)
        where T : class
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
        return ReadArrayLength(fieldName, codec);
    }

    internal T? ReadReferenceArrayElement<T>(string fieldName, int index)
        where T : class
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
        return ReadArrayElement(fieldName, index, codec);
    }

    internal void WriteReferenceArrayElement<T>(
        string fieldName,
        int index,
        T? value)
        where T : class
    {
        ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
        WriteArrayElement<T>(fieldName, index, value!, codec);
    }

    internal void ReplaceWholeReferenceArray<T>(string fieldName, T[]? values)
        where T : class
        => ReplaceWholeArray(fieldName, values, ScriptCollectionCodec<T>.CreateReferenceRid());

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

    internal void WriteDynamicValue<T>(
        string fieldName,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        byte[] current = ReadPayload(fieldName);
        ApplyMutation(fieldName, current, writer => codec.WriteDetachedValue(writer, value));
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

    internal List<T>? ReadWholeList<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        T[]? values = ReadWholeArray(fieldName, codec);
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

    public ulong GetListVersion(string fieldName) => GetVersion(fieldName);

    public int GetListCount<T>(string fieldName, ScriptCollectionCodec<T> codec)
        => RequirePresent(ParseSequence(fieldName, codec)).Count;

    public T GetListElement<T>(
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence sequence = RequirePresent(ParseSequence(fieldName, codec));
        RequireIndex(index, sequence.Count);
        return Decode(codec, sequence.Elements[index], fieldName, ReferenceFieldRole.DynamicElement);
    }

    public void SetListElement<T>(
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence sequence = RequirePresent(ParseSequence(fieldName, codec));
        RequireIndex(index, sequence.Count);
        T[] values = DecodeSequence(sequence, codec, fieldName, ReferenceFieldRole.DynamicElement);
        values[index] = value;
        ReplaceSequence(fieldName, sequence.Payload, values, codec);
    }

    public void InsertListElement<T>(
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence sequence = RequirePresent(ParseSequence(fieldName, codec));
        int insertionIndex = index == -1 ? sequence.Count : index;
        if ((uint)insertionIndex > (uint)sequence.Count)
            throw new ArgumentOutOfRangeException(nameof(index));

        T[] current = DecodeSequence(sequence, codec, fieldName, ReferenceFieldRole.DynamicElement);
        var values = new T[checked(current.Length + 1)];
        Array.Copy(current, 0, values, 0, insertionIndex);
        values[insertionIndex] = value;
        Array.Copy(current, insertionIndex, values, insertionIndex + 1, current.Length - insertionIndex);
        ReplaceSequence(fieldName, sequence.Payload, values, codec);
    }

    public void RemoveListElement<T>(
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence sequence = RequirePresent(ParseSequence(fieldName, codec));
        RequireIndex(index, sequence.Count);
        T[] current = DecodeSequence(sequence, codec, fieldName, ReferenceFieldRole.DynamicElement);
        var values = new T[current.Length - 1];
        Array.Copy(current, 0, values, 0, index);
        Array.Copy(current, index + 1, values, index, current.Length - index - 1);
        ReplaceSequence(fieldName, sequence.Payload, values, codec);
    }

    public void ReplaceList<T>(
        string fieldName,
        T[] values,
        ScriptCollectionCodec<T> codec)
    {
        ArgumentNullException.ThrowIfNull(values);
        ParsedSequence current = ParseSequence(fieldName, codec);
        ReplaceSequence(fieldName, current.Payload, values, codec);
    }

    public ulong GetHashCollectionVersion(string fieldName) => GetVersion(fieldName);

    public int GetDictionaryCount<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => RequirePresent(ParseDictionary(fieldName, keyCodec, valueCodec)).Count;

    public bool TryGetDictionaryValue<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        out TValue value)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldName, keyCodec, valueCodec));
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
            fieldName,
            ReferenceFieldRole.DynamicValue);
        return true;
    }

    public DictionaryWriteResult UpsertDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        TValue value,
        bool addOnly)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldName, keyCodec, valueCodec));
        byte[] encodedKey = EncodeDictionaryKey(keyCodec, key);
        int existingIndex = FindDictionaryKey(dictionary, encodedKey, keyCodec);
        if (existingIndex >= 0 && addOnly)
            return DictionaryWriteResult.AlreadyExists;

        List<DictionaryValue<TKey, TValue>> values = DecodeDictionary(
            dictionary,
            keyCodec,
            valueCodec,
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

        ReplaceDictionary(fieldName, dictionary.Payload, values, keyCodec, valueCodec);
        return existingIndex >= 0 ? DictionaryWriteResult.Replaced : DictionaryWriteResult.Inserted;
    }

    public bool RemoveDictionaryValue<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldName, keyCodec, valueCodec));
        byte[] encodedKey = EncodeDictionaryKey(keyCodec, key);
        int existingIndex = FindDictionaryKey(dictionary, encodedKey, keyCodec);
        if (existingIndex < 0)
            return false;

        List<DictionaryValue<TKey, TValue>> values = DecodeDictionary(
            dictionary,
            keyCodec,
            valueCodec,
            fieldName);
        values.RemoveAt(existingIndex);
        ReplaceDictionary(fieldName, dictionary.Payload, values, keyCodec, valueCodec);
        return true;
    }

    public KeyValuePair<TKey, TValue> GetDictionaryEntry<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        int index)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldName, keyCodec, valueCodec));
        RequireIndex(index, dictionary.Count);
        ParsedDictionaryEntry entry = dictionary.Entries[index];
        return new KeyValuePair<TKey, TValue>(
            keyCodec.Decode(entry.Key),
            Decode(valueCodec, entry.Value, fieldName, ReferenceFieldRole.DynamicValue));
    }

    public void ClearDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        ParsedDictionary dictionary = RequirePresent(ParseDictionary(fieldName, keyCodec, valueCodec));
        ReplaceDictionary(
            fieldName,
            dictionary.Payload,
            Array.Empty<DictionaryValue<TKey, TValue>>(),
            keyCodec,
            valueCodec);
    }

    public int GetHashSetCount<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
        => RequirePresent(ParseSet(fieldName, codec)).Count;

    public bool HashSetContains<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldName, codec));
        return FindSetElement(set, codec, fieldName, element) >= 0;
    }

    public bool AddHashSetElement<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldName, codec));
        if (FindSetElement(set, codec, fieldName, element) >= 0)
            return false;

        T[] current = DecodeSequence(set, codec, fieldName, ReferenceFieldRole.DynamicElement);
        var values = new T[checked(current.Length + 1)];
        current.CopyTo(values, 0);
        values[^1] = element;
        ReplaceSet(fieldName, set.Payload, values, codec);
        return true;
    }

    public bool RemoveHashSetElement<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldName, codec));
        int index = FindSetElement(set, codec, fieldName, element);
        if (index < 0)
            return false;

        T[] current = DecodeSequence(set, codec, fieldName, ReferenceFieldRole.DynamicElement);
        var values = new T[current.Length - 1];
        Array.Copy(current, 0, values, 0, index);
        Array.Copy(current, index + 1, values, index, current.Length - index - 1);
        ReplaceSet(fieldName, set.Payload, values, codec);
        return true;
    }

    public T GetHashSetElement<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        int index)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldName, codec));
        RequireIndex(index, set.Count);
        return Decode(codec, set.Elements[index], fieldName, ReferenceFieldRole.DynamicElement);
    }

    public void ClearHashSet<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParsedSequence set = RequirePresent(ParseSet(fieldName, codec));
        ReplaceSet(fieldName, set.Payload, Array.Empty<T>(), codec);
    }

    private ParsedSequence ParseSequence<T>(string fieldName, ScriptCollectionCodec<T> codec)
        => ParseSequencePayload(ReadPayload(fieldName), fieldName, codec);

    private ParsedSequence ParseSet<T>(string fieldName, ScriptCollectionCodec<T> codec)
    {
        ParsedSequence set = ParseSequencePayload(ReadPayload(fieldName), fieldName, codec);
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
            return new ParsedSequence(payload, IsNull: true, Elements: Array.Empty<byte[]>());
        if (count > payload.Length - sizeof(int))
            throw Malformed(fieldName, $"count {count} cannot fit in {payload.Length} bytes");

        var elements = new byte[count][];
        int offset = sizeof(int);
        for (int index = 0; index < count; index++)
        {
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
        return new ParsedSequence(payload, IsNull: false, elements);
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
            byte[] key = ReadElement(payload, ref offset, keyCodec, fieldName, index, "key");
            if (keyCodec.IsString && BinaryPrimitives.ReadInt32LittleEndian(key) == -1)
                throw Malformed(fieldName, $"dictionary entry {index} has a null string key");
            byte[] value = ReadElement(payload, ref offset, valueCodec, fieldName, index, "value");
            entries[index] = new ParsedDictionaryEntry(key, value);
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

    private static byte[] ReadElement<T>(
        byte[] payload,
        ref int offset,
        ScriptCollectionCodec<T> codec,
        string fieldName,
        int index,
        string role)
    {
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
    {
        if (!codec.RequiresReferenceContext)
            return codec.Decode(bytes);

        if (!codec.IsReferenceRid)
        {
            return codec.Decode(
                bytes,
                (aggregatePath, referenceId) =>
                    Resolve(fieldName, role, aggregatePath, referenceId));
        }

        ulong referenceId = BinaryPrimitives.ReadUInt64LittleEndian(bytes);
        IAcaciaReferenceObject? resolved = Resolve(
            fieldName,
            role,
            aggregatePath: null,
            referenceId);
        if (resolved is null)
            return default!;
        if (resolved is T typed)
            return typed;
        throw new InvalidOperationException(
            $"Native reference contract validation returned an object incompatible with collection field '{fieldName}'.");
    }

    private IAcaciaReferenceObject? Resolve(
        string fieldName,
        ReferenceFieldRole role,
        string? aggregatePath,
        ulong referenceId)
    {
        if (_scriptOwner is not null)
        {
            return ScriptReferenceRuntime.ResolveScriptField(
                _scriptOwner.Entity.Inner.Bits,
                _scriptOwner.ScriptTypeId,
                fieldName,
                role,
                aggregatePath,
                referenceId);
        }
        return ScriptReferenceRuntime.ResolveReferenceField(
            _referenceOwner!,
            fieldName,
            role,
            aggregatePath,
            referenceId);
    }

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
        string fieldName)
        where TKey : notnull
    {
        var values = new List<DictionaryValue<TKey, TValue>>(dictionary.Count);
        foreach (ParsedDictionaryEntry entry in dictionary.Entries)
        {
            values.Add(new DictionaryValue<TKey, TValue>(
                keyCodec.Decode(entry.Key),
                Decode(valueCodec, entry.Value, fieldName, ReferenceFieldRole.DynamicValue),
                entry.Key));
        }
        return values;
    }

    private int FindSetElement<T>(
        ParsedSequence set,
        ScriptCollectionCodec<T> codec,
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
            T current = Decode(codec, set.Elements[index], fieldName, ReferenceFieldRole.DynamicElement);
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

    private void ApplyMutation(
        string fieldName,
        byte[] expected,
        Action<AcaciaReferenceValueWriter> writeReplacement)
    {
        RequireThread();
        (ulong entityBits, ulong requiredTableOwnerId) = GetGraphIdentity();
        var writer = new ScriptReferenceMutationWriter(entityBits, requiredTableOwnerId);
        writer.AddPatch(fieldName, expected, writeReplacement);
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
        return _scriptOwner is not null
            ? _scriptOwner.ReadReferenceCollectionPayload(fieldName)
            : ScriptReferenceRuntime.ReadDynamicFieldBytes(_referenceOwner!, fieldName);
    }

    private ulong GetVersion(string fieldName)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(fieldName);
        RequireThread();
        if (_scriptOwner is not null)
            return _scriptOwner.ReferenceCollectionVersion(fieldName);

        ReferenceAttachment attachment = _referenceOwner!.AcaciaReferenceAttachment;
        if (!attachment.IsAttached)
        {
            throw new InvalidOperationException(
                $"A reference collection version can only be read from an attached reference object; its current state is {attachment.State}.");
        }
        ulong revision = ScriptReferenceRuntime.GetReferenceTableRevision(
            attachment.EntityBits,
            attachment.TableOwnerId);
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
        byte[][] Elements) : IParsedCollection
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

    private sealed record ParsedDictionaryEntry(byte[] Key, byte[] Value);

    private sealed record DictionaryValue<TKey, TValue>(
        TKey Key,
        TValue Value,
        byte[] EncodedKey)
        where TKey : notnull;
}
