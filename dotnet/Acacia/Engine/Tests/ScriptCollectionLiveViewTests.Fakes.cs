using Acacia.Engine.Serialization;

namespace Acacia.Engine.Tests;

internal sealed class WholeAssignmentHarness : AcaciaScript
{
    internal void ReplaceDictionary(Dictionary<string, int> value)
        => WriteWholeDictionaryValue(2, "Values", 13, 1, value);

    internal void ReplaceSet(HashSet<string> value)
        => WriteWholeHashSetValue(3, "Tags", 13, value);
}

internal sealed class FakeCollectionScript : AcaciaScript
{
}

internal sealed class FakeCollectionStorageBackend : IScriptCollectionStorageBackend
{
    private delegate bool ByteSequenceComparer(
        ReadOnlySpan<byte> left,
        ReadOnlySpan<byte> right);

    private readonly List<(byte[] Key, byte[] Value)> _dictionary = new();
    private readonly List<byte[]> _set = new();
    private ulong _version = 1;

    public void RequireThread()
    {
    }

    public ulong GetListVersion(uint fieldId, string fieldName) =>
        throw new NotSupportedException();

    public int GetListCount<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec) =>
        throw new NotSupportedException();

    public bool IsListNull<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec) =>
        throw new NotSupportedException();

    public T GetListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec) =>
        throw new NotSupportedException();

    public void SetListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec) =>
        throw new NotSupportedException();

    public void InsertListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec) =>
        throw new NotSupportedException();

    public void RemoveListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec) =>
        throw new NotSupportedException();

    public void ReplaceList<T>(
        uint fieldId,
        string fieldName,
        T[] values,
        ScriptCollectionCodec<T> codec) =>
        throw new NotSupportedException();

    public ulong GetHashCollectionVersion(uint fieldId, string fieldName)
    {
        RequireField(fieldId, fieldName);
        return _version;
    }

    public int GetDictionaryCount<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireField(fieldId, fieldName, 2, "Values");
        return _dictionary.Count;
    }

    public bool IsDictionaryNull<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireField(fieldId, fieldName, 2, "Values");
        return false;
    }

    public bool TryGetDictionaryValue<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        out TValue value)
        where TKey : notnull
    {
        RequireField(fieldId, fieldName, 2, "Values");
        byte[] encodedKey = keyCodec.Encode(key);
        int index = Find(_dictionary.Select(entry => entry.Key), encodedKey, keyCodec.WireEquals);
        if (index < 0)
        {
            value = default!;
            return false;
        }
        value = valueCodec.Decode(_dictionary[index].Value);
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
        RequireField(fieldId, fieldName, 2, "Values");
        byte[] encodedKey = keyCodec.Encode(key);
        byte[] encodedValue = valueCodec.Encode(value);
        int index = Find(
            _dictionary.Select(entry => entry.Key),
            encodedKey,
            keyCodec.WireEquals);
        if (index >= 0)
        {
            if (addOnly)
                return DictionaryWriteResult.AlreadyExists;
            _dictionary[index] = (encodedKey, encodedValue);
            _version++;
            return DictionaryWriteResult.Replaced;
        }
        _dictionary.Add((encodedKey, encodedValue));
        _version++;
        return DictionaryWriteResult.Inserted;
    }

    public bool RemoveDictionaryValue<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key)
        where TKey : notnull
    {
        RequireField(fieldId, fieldName, 2, "Values");
        byte[] encodedKey = keyCodec.Encode(key);
        int index = Find(
            _dictionary.Select(entry => entry.Key),
            encodedKey,
            keyCodec.WireEquals);
        if (index < 0)
            return false;
        _dictionary.RemoveAt(index);
        _version++;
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
        RequireField(fieldId, fieldName, 2, "Values");
        (byte[] key, byte[] value) = _dictionary[index];
        return new KeyValuePair<TKey, TValue>(keyCodec.Decode(key), valueCodec.Decode(value));
    }

    public void ClearDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireField(fieldId, fieldName, 2, "Values");
        if (_dictionary.Count == 0)
            return;
        _dictionary.Clear();
        _version++;
    }

    public int GetHashSetCount<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        RequireField(fieldId, fieldName, 3, "Tags");
        return _set.Count;
    }

    public bool IsHashSetNull<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        RequireField(fieldId, fieldName, 3, "Tags");
        return false;
    }

    public bool HashSetContains<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        RequireField(fieldId, fieldName, 3, "Tags");
        byte[] encoded = codec.Encode(element);
        return Find(_set, encoded, codec.WireEquals) >= 0;
    }

    public bool AddHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        RequireField(fieldId, fieldName, 3, "Tags");
        byte[] encoded = codec.Encode(element);
        if (Find(_set, encoded, codec.WireEquals) >= 0)
            return false;
        _set.Add(encoded);
        _version++;
        return true;
    }

    public bool RemoveHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        RequireField(fieldId, fieldName, 3, "Tags");
        byte[] encoded = codec.Encode(element);
        int index = Find(_set, encoded, codec.WireEquals);
        if (index < 0)
            return false;
        _set.RemoveAt(index);
        _version++;
        return true;
    }

    public T GetHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        int index)
    {
        RequireField(fieldId, fieldName, 3, "Tags");
        return codec.Decode(_set[index]);
    }

    public void ClearHashSet<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        RequireField(fieldId, fieldName, 3, "Tags");
        if (_set.Count == 0)
            return;
        _set.Clear();
        _version++;
    }

    private static void RequireField(uint fieldId, string fieldName)
    {
        if (fieldId == 2 && fieldName == "Values" || fieldId == 3 && fieldName == "Tags")
            return;
        throw new InvalidOperationException($"Unexpected collection field {fieldId}:{fieldName}.");
    }

    private static void RequireField(
        uint fieldId,
        string fieldName,
        uint expectedFieldId,
        string expectedFieldName)
    {
        if (fieldId != expectedFieldId || fieldName != expectedFieldName)
        {
            throw new InvalidOperationException(
                $"Expected collection field {expectedFieldId}:{expectedFieldName}, got {fieldId}:{fieldName}.");
        }
    }

    private static int Find(
        IEnumerable<byte[]> values,
        byte[] candidate,
        ByteSequenceComparer equals)
    {
        int index = 0;
        foreach (byte[] value in values)
        {
            if (equals(value, candidate))
                return index;
            index++;
        }
        return -1;
    }
}
