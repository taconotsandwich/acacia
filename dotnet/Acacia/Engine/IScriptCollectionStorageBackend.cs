using Acacia.Engine.Serialization;

namespace Acacia.Engine;

internal interface IScriptCollectionStorageBackend
{
    void RequireThread();

    ulong GetListVersion(uint fieldId, string fieldName);

    int GetListCount<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec);

    bool IsListNull<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec);

    T GetListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec);

    void SetListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec);

    void InsertListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec);

    void RemoveListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec);

    void ReplaceList<T>(
        uint fieldId,
        string fieldName,
        T[] values,
        ScriptCollectionCodec<T> codec);

    ulong GetHashCollectionVersion(uint fieldId, string fieldName);

    int GetDictionaryCount<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull;

    bool IsDictionaryNull<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull;

    bool TryGetDictionaryValue<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        out TValue value)
        where TKey : notnull;

    DictionaryWriteResult UpsertDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key,
        TValue value,
        bool addOnly)
        where TKey : notnull;

    bool RemoveDictionaryValue<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key)
        where TKey : notnull;

    KeyValuePair<TKey, TValue> GetDictionaryEntry<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        int index)
        where TKey : notnull;

    void ClearDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull;

    int GetHashSetCount<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec);

    bool IsHashSetNull<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec);

    bool HashSetContains<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element);

    bool AddHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element);

    bool RemoveHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element);

    T GetHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        int index);

    void ClearHashSet<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec);
}
