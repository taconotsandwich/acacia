using System.Runtime.CompilerServices;

namespace Acacia.Engine;

internal interface IScriptCollectionStorageBackend
{
    void RequireThread();

    ulong GetListVersion(string fieldName);

    int GetListCount<T>(string fieldName, ScriptCollectionCodec<T> codec);

    T GetListElement<T>(
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec);

    void SetListElement<T>(
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec);

    void InsertListElement<T>(
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec);

    void RemoveListElement<T>(
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec);

    void ReplaceList<T>(
        string fieldName,
        T[] values,
        ScriptCollectionCodec<T> codec);

    ulong GetHashCollectionVersion(string fieldName);

    int GetDictionaryCount<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull;

    bool TryGetDictionaryValue<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        out TValue value)
        where TKey : notnull;

    DictionaryWriteResult UpsertDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        TValue value,
        bool addOnly)
        where TKey : notnull;

    bool RemoveDictionaryValue<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key)
        where TKey : notnull;

    KeyValuePair<TKey, TValue> GetDictionaryEntry<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        int index)
        where TKey : notnull;

    void ClearDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull;

    int GetHashSetCount<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec);

    bool HashSetContains<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element);

    bool AddHashSetElement<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element);

    bool RemoveHashSetElement<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element);

    T GetHashSetElement<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        int index);

    void ClearHashSet<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec);
}

internal sealed class AcaciaScriptCollectionStorageBackend : IScriptCollectionStorageBackend
{
    private static readonly ConditionalWeakTable<AcaciaScript, AcaciaScriptCollectionStorageBackend> Backends = new();

    private readonly AcaciaScript _owner;

    private AcaciaScriptCollectionStorageBackend(AcaciaScript owner)
    {
        _owner = owner;
    }

    internal static IScriptCollectionStorageBackend For(AcaciaScript owner)
    {
        ArgumentNullException.ThrowIfNull(owner);
        return Backends.GetValue(owner, static key => new AcaciaScriptCollectionStorageBackend(key));
    }

    public void RequireThread() => _owner.RequireCollectionThread();

    public ulong GetListVersion(string fieldName) => _owner.ListVersion(fieldName);

    public int GetListCount<T>(string fieldName, ScriptCollectionCodec<T> codec)
        => _owner.ListCount(fieldName);

    public T GetListElement<T>(
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        if (codec.IsAggregate)
            return _owner.ListGetAggregateElement(fieldName, index, codec);
        if (codec.IsReference)
            return codec.ResolveReference(_owner.ListGetRefElement(fieldName, index, codec.Tag));
        if (codec.IsString)
            return (T)(object?)_owner.ListGetStringElement(fieldName, index)!;
        return _owner.ListGetValueElement<T>(fieldName, index, codec.Tag);
    }

    public void SetListElement<T>(
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        if (codec.IsAggregate)
        {
            _owner.ListSetAggregateElement(fieldName, index, value, codec);
            return;
        }
        if (codec.IsReference)
        {
            _owner.ListSetRefElement(fieldName, index, codec.Tag, codec.ExtractReference(value));
            return;
        }
        if (codec.IsString)
        {
            _owner.ListSetStringElement(fieldName, index, (string?)(object?)value);
            return;
        }
        _owner.ListSetValueElement(fieldName, index, codec.Tag, value);
    }

    public void InsertListElement<T>(
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        if (codec.IsAggregate)
        {
            _owner.ListInsertAggregateElement(fieldName, index, value, codec);
            return;
        }
        if (codec.IsReference)
        {
            _owner.ListInsertRefElement(fieldName, index, codec.Tag, codec.ExtractReference(value));
            return;
        }
        if (codec.IsString)
        {
            _owner.ListInsertStringElement(fieldName, index, (string?)(object?)value);
            return;
        }
        _owner.ListInsertValueElement(fieldName, index, codec.Tag, value);
    }

    public void RemoveListElement<T>(
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
        => _owner.ListRemoveElement(fieldName, index, codec.Tag);

    public void ReplaceList<T>(
        string fieldName,
        T[] values,
        ScriptCollectionCodec<T> codec)
    {
        if (codec.IsAggregate)
        {
            _owner.ListReplaceAggregates(fieldName, values, codec);
            return;
        }
        if (codec.IsReference)
        {
            var references = new Guid[values.Length];
            for (int i = 0; i < values.Length; i++)
                references[i] = codec.ExtractReference(values[i]);
            _owner.ListReplaceRefs(fieldName, references);
            return;
        }
        if (codec.IsString)
        {
            var strings = new string[values.Length];
            for (int i = 0; i < values.Length; i++)
                strings[i] = (string)(object)values[i]!;
            _owner.ListReplaceStrings(fieldName, strings);
            return;
        }
        _owner.ListReplaceValues(fieldName, codec.Tag, values);
    }

    public ulong GetHashCollectionVersion(string fieldName)
        => _owner.CollectionVersion(fieldName);

    public int GetDictionaryCount<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => _owner.DictionaryCount(fieldName, keyCodec.Tag, valueCodec.Tag);

    public bool TryGetDictionaryValue<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        out TValue value)
        where TKey : notnull
    {
        bool found = _owner.DictionaryTryGet(
            fieldName,
            keyCodec.Tag,
            valueCodec.Tag,
            keyCodec.Encode(key),
            out byte[] encodedValue);
        value = found ? valueCodec.Decode(encodedValue) : default!;
        return found;
    }

    public DictionaryWriteResult UpsertDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        TValue value,
        bool addOnly)
        where TKey : notnull
        => _owner.DictionaryUpsert(
            fieldName,
            keyCodec.Tag,
            valueCodec.Tag,
            keyCodec.Encode(key),
            valueCodec.Encode(value),
            addOnly);

    public bool RemoveDictionaryValue<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key)
        where TKey : notnull
        => _owner.DictionaryRemove(
            fieldName,
            keyCodec.Tag,
            valueCodec.Tag,
            keyCodec.Encode(key));

    public KeyValuePair<TKey, TValue> GetDictionaryEntry<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        int index)
        where TKey : notnull
    {
        (byte[] key, byte[] value) = _owner.DictionaryEntry(
            fieldName,
            keyCodec.Tag,
            valueCodec.Tag,
            index);
        return new KeyValuePair<TKey, TValue>(keyCodec.Decode(key), valueCodec.Decode(value));
    }

    public void ClearDictionary<TKey, TValue>(
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
        => _owner.DictionaryClear(fieldName, keyCodec.Tag, valueCodec.Tag);

    public int GetHashSetCount<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
        => _owner.HashSetCount(fieldName, codec.Tag);

    public bool HashSetContains<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        if (codec.IsAggregate)
            RequireThread();
        return _owner.HashSetContains(fieldName, codec.Tag, codec.Encode(element));
    }

    public bool AddHashSetElement<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        if (codec.IsAggregate)
            RequireThread();
        return _owner.HashSetAdd(fieldName, codec.Tag, codec.Encode(element));
    }

    public bool RemoveHashSetElement<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        if (codec.IsAggregate)
            RequireThread();
        return _owner.HashSetRemove(fieldName, codec.Tag, codec.Encode(element));
    }

    public T GetHashSetElement<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec,
        int index)
        => codec.Decode(_owner.HashSetElement(fieldName, codec.Tag, index));

    public void ClearHashSet<T>(
        string fieldName,
        ScriptCollectionCodec<T> codec)
        => _owner.HashSetClear(fieldName, codec.Tag);
}
