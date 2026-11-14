using System.Runtime.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>A live collection view over a script or reference field, which can be null.</summary>
internal interface IScriptCollectionView
{
    /// <summary>Whether the field the view reads is null.</summary>
    bool IsFieldNull { get; }
}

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

internal sealed partial class AcaciaScriptCollectionStorageBackend : IScriptCollectionStorageBackend
{
    private static readonly ConditionalWeakTable<AcaciaScript, AcaciaScriptCollectionStorageBackend> Backends = new();

    private readonly AcaciaScript _owner;
    private readonly Dictionary<uint, ParserIdentity> _parserIdentities = new();

    private enum ParserKind : byte
    {
        Sequence,
        Dictionary,
        Set,
    }

    private sealed class ParserIdentity
    {
        internal ParserIdentity(ParserKind kind, object primary, object? secondary)
        {
            Kind = kind;
            Primary = primary;
            Secondary = secondary;
        }

        internal ParserKind Kind { get; }
        internal object Primary { get; }
        internal object? Secondary { get; }
    }

    private interface ICachedCollection
    {
        bool IsNull { get; }
    }

    private sealed record CachedSequence<T>(bool IsNull, T[] Values) : ICachedCollection;

    private sealed record CachedDictionary<TKey, TValue>(
        bool IsNull,
        Dictionary<TKey, TValue> Values,
        KeyValuePair<TKey, TValue>[] Ordered)
        : ICachedCollection
        where TKey : notnull;

    private sealed record CachedSet<T>(
        bool IsNull,
        HashSet<T> Values,
        T[] Ordered) : ICachedCollection;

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

    public ulong GetListVersion(uint fieldId, string fieldName)
    {
        RequireThread();
        return _owner.ListVersion(fieldId, fieldName);
    }

    public int GetListCount<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        return RequirePresent(Sequence(fieldId, fieldName, codec), fieldName).Values.Length;
    }

    public bool IsListNull<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        return Sequence(fieldId, fieldName, codec).IsNull;
    }

    public T GetListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        CachedSequence<T> sequence = RequirePresent(Sequence(fieldId, fieldName, codec), fieldName);
        RequireIndex(index, sequence.Values.Length);
        return sequence.Values[index];
    }

    public void SetListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        CachedSequence<T> sequence = RequirePresent(Sequence(fieldId, fieldName, codec), fieldName);
        RequireIndex(index, sequence.Values.Length);
        T[] replacement = sequence.Values.ToArray();
        replacement[index] = value;
        WriteSequence(fieldId, replacement, codec);
    }

    public void InsertListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        CachedSequence<T> sequence = RequirePresent(Sequence(fieldId, fieldName, codec), fieldName);
        int insertionIndex = index == -1 ? sequence.Values.Length : index;
        if ((uint)insertionIndex > (uint)sequence.Values.Length)
            throw new ArgumentOutOfRangeException(nameof(index));
        var replacement = new T[checked(sequence.Values.Length + 1)];
        Array.Copy(sequence.Values, 0, replacement, 0, insertionIndex);
        replacement[insertionIndex] = value;
        Array.Copy(
            sequence.Values,
            insertionIndex,
            replacement,
            insertionIndex + 1,
            sequence.Values.Length - insertionIndex);
        WriteSequence(fieldId, replacement, codec);
    }

    public void RemoveListElement<T>(
        uint fieldId,
        string fieldName,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        CachedSequence<T> sequence = RequirePresent(Sequence(fieldId, fieldName, codec), fieldName);
        RequireIndex(index, sequence.Values.Length);
        var replacement = new T[sequence.Values.Length - 1];
        Array.Copy(sequence.Values, 0, replacement, 0, index);
        Array.Copy(sequence.Values, index + 1, replacement, index, replacement.Length - index);
        WriteSequence(fieldId, replacement, codec);
    }

    public void ReplaceList<T>(
        uint fieldId,
        string fieldName,
        T[] values,
        ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        ArgumentNullException.ThrowIfNull(values);
        WriteSequence(fieldId, values, codec);
    }

    public ulong GetHashCollectionVersion(uint fieldId, string fieldName)
    {
        RequireThread();
        return _owner.ReferenceCollectionVersion(fieldId, fieldName);
    }

    public int GetDictionaryCount<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireThread();
        return RequirePresent(
            Dictionary(fieldId, fieldName, keyCodec, valueCodec),
            fieldName).Values.Count;
    }

    public bool IsDictionaryNull<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireThread();
        return Dictionary(fieldId, fieldName, keyCodec, valueCodec).IsNull;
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
        RequireThread();
        if (key is null)
            throw new ArgumentNullException(nameof(key));
        CachedDictionary<TKey, TValue> dictionary = RequirePresent(
            Dictionary(fieldId, fieldName, keyCodec, valueCodec),
            fieldName);
        return dictionary.Values.TryGetValue(key, out value!);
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
        RequireThread();
        if (key is null)
            throw new ArgumentNullException(nameof(key));
        CachedDictionary<TKey, TValue> dictionary = RequirePresent(
            Dictionary(fieldId, fieldName, keyCodec, valueCodec),
            fieldName);
        bool existed = dictionary.Values.ContainsKey(key);
        if (existed && addOnly)
            return DictionaryWriteResult.AlreadyExists;
        var replacement = new Dictionary<TKey, TValue>(dictionary.Values, keyCodec.Comparer)
        {
            [key] = value,
        };
        WriteDictionary(fieldId, replacement, keyCodec, valueCodec);
        return existed ? DictionaryWriteResult.Replaced : DictionaryWriteResult.Inserted;
    }

    public bool RemoveDictionaryValue<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec,
        TKey key)
        where TKey : notnull
    {
        RequireThread();
        if (key is null)
            throw new ArgumentNullException(nameof(key));
        CachedDictionary<TKey, TValue> dictionary = RequirePresent(
            Dictionary(fieldId, fieldName, keyCodec, valueCodec),
            fieldName);
        var replacement = new Dictionary<TKey, TValue>(dictionary.Values, keyCodec.Comparer);
        if (!replacement.Remove(key))
            return false;
        WriteDictionary(fieldId, replacement, keyCodec, valueCodec);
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
        RequireThread();
        CachedDictionary<TKey, TValue> dictionary = RequirePresent(
            Dictionary(fieldId, fieldName, keyCodec, valueCodec),
            fieldName);
        RequireIndex(index, dictionary.Ordered.Length);
        return dictionary.Ordered[index];
    }

    public void ClearDictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireThread();
        WriteDictionary(
            fieldId,
            new Dictionary<TKey, TValue>(keyCodec.Comparer),
            keyCodec,
            valueCodec);
    }

    public int GetHashSetCount<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        return RequirePresent(Set(fieldId, fieldName, codec), fieldName).Values.Count;
    }

    public bool IsHashSetNull<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        return Set(fieldId, fieldName, codec).IsNull;
    }

    public bool HashSetContains<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        RequireThread();
        return RequirePresent(Set(fieldId, fieldName, codec), fieldName)
            .Values.Contains(element);
    }

    public bool AddHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        RequireThread();
        CachedSet<T> set = RequirePresent(Set(fieldId, fieldName, codec), fieldName);
        var replacement = new HashSet<T>(set.Values, codec.Comparer);
        if (!replacement.Add(element))
            return false;
        WriteSet(fieldId, replacement, codec);
        return true;
    }

    public bool RemoveHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        T element)
    {
        RequireThread();
        CachedSet<T> set = RequirePresent(Set(fieldId, fieldName, codec), fieldName);
        var replacement = new HashSet<T>(set.Values, codec.Comparer);
        if (!replacement.Remove(element))
            return false;
        WriteSet(fieldId, replacement, codec);
        return true;
    }
}
