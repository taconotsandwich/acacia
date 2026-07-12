using System.Runtime.CompilerServices;

namespace Acacia.Engine;

internal interface IScriptCollectionStorageBackend
{
    void RequireThread();

    ulong GetListVersion(uint fieldId, string fieldName);

    int GetListCount<T>(uint fieldId, string fieldName, ScriptCollectionCodec<T> codec);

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

internal sealed class AcaciaScriptCollectionStorageBackend : IScriptCollectionStorageBackend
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

    public T GetHashSetElement<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec,
        int index)
    {
        RequireThread();
        CachedSet<T> set = RequirePresent(Set(fieldId, fieldName, codec), fieldName);
        RequireIndex(index, set.Ordered.Length);
        return set.Ordered[index];
    }

    public void ClearHashSet<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        RequireThread();
        WriteSet(fieldId, new HashSet<T>(codec.Comparer), codec);
    }

    private CachedSequence<T> Sequence<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParserIdentity identity = Identity(fieldId, ParserKind.Sequence, codec, null);
        ScriptCachedDynamicField field = _owner.OwnerCache.DynamicField(fieldId);
        return field.GetOrCreateParsed(
            identity,
            payload => ParseSequence(payload.Span, field, fieldName, codec));
    }

    private CachedDictionary<TKey, TValue> Dictionary<TKey, TValue>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        ParserIdentity identity = Identity(
            fieldId,
            ParserKind.Dictionary,
            keyCodec,
            valueCodec);
        ScriptCachedDynamicField field = _owner.OwnerCache.DynamicField(fieldId);
        return field.GetOrCreateParsed(
            identity,
            payload => ParseDictionary(
                payload.Span,
                field,
                fieldName,
                keyCodec,
                valueCodec));
    }

    private CachedSet<T> Set<T>(
        uint fieldId,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        ParserIdentity identity = Identity(fieldId, ParserKind.Set, codec, null);
        ScriptCachedDynamicField field = _owner.OwnerCache.DynamicField(fieldId);
        return field.GetOrCreateParsed(
            identity,
            payload => ParseSet(payload.Span, field, fieldName, codec));
    }

    private ParserIdentity Identity(
        uint fieldId,
        ParserKind kind,
        object primary,
        object? secondary)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (_parserIdentities.TryGetValue(fieldId, out ParserIdentity? identity))
        {
            if (identity.Kind != kind ||
                !ReferenceEquals(identity.Primary, primary) ||
                !ReferenceEquals(identity.Secondary, secondary))
            {
                throw new InvalidOperationException(
                    $"Dynamic field {fieldId} was accessed with colliding collection metadata.");
            }
            return identity;
        }
        identity = new ParserIdentity(kind, primary, secondary);
        _parserIdentities.Add(fieldId, identity);
        return identity;
    }

    private static CachedSequence<T> ParseSequence<T>(
        ReadOnlySpan<byte> payload,
        ScriptCachedDynamicField field,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        int count = ParseCount(payload, field, fieldName, out bool isNull);
        if (isNull)
            return new CachedSequence<T>(true, Array.Empty<T>());
        var values = new T[count];
        int offset = sizeof(int);
        for (int index = 0; index < count; index++)
        {
            int length = ElementLength(payload[offset..], codec, fieldName, index, "element");
            values[index] = Decode(codec, payload.Slice(offset, length), fieldName, index, "element");
            offset = checked(offset + length);
        }
        RequireConsumed(payload, offset, fieldName);
        return new CachedSequence<T>(false, values);
    }

    private static CachedDictionary<TKey, TValue> ParseDictionary<TKey, TValue>(
        ReadOnlySpan<byte> payload,
        ScriptCachedDynamicField field,
        string fieldName,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        int count = ParseCount(payload, field, fieldName, out bool isNull);
        var values = new Dictionary<TKey, TValue>(count, keyCodec.Comparer);
        if (isNull)
        {
            return new CachedDictionary<TKey, TValue>(
                true,
                values,
                Array.Empty<KeyValuePair<TKey, TValue>>());
        }
        var ordered = new KeyValuePair<TKey, TValue>[count];
        int offset = sizeof(int);
        for (int index = 0; index < count; index++)
        {
            int keyLength = ElementLength(payload[offset..], keyCodec, fieldName, index, "key");
            TKey key = Decode(keyCodec, payload.Slice(offset, keyLength), fieldName, index, "key");
            offset = checked(offset + keyLength);
            if (key is null)
                throw Malformed(fieldName, $"entry {index} has a null key");
            int valueLength = ElementLength(payload[offset..], valueCodec, fieldName, index, "value");
            TValue value = Decode(
                valueCodec,
                payload.Slice(offset, valueLength),
                fieldName,
                index,
                "value");
            offset = checked(offset + valueLength);
            if (!values.TryAdd(key, value))
                throw Malformed(fieldName, $"entry {index} has a duplicate key");
            ordered[index] = new KeyValuePair<TKey, TValue>(key, value);
        }
        RequireConsumed(payload, offset, fieldName);
        return new CachedDictionary<TKey, TValue>(false, values, ordered);
    }

    private static CachedSet<T> ParseSet<T>(
        ReadOnlySpan<byte> payload,
        ScriptCachedDynamicField field,
        string fieldName,
        ScriptCollectionCodec<T> codec)
    {
        int count = ParseCount(payload, field, fieldName, out bool isNull);
        var values = new HashSet<T>(codec.Comparer);
        if (isNull)
            return new CachedSet<T>(true, values, Array.Empty<T>());
        var ordered = new T[count];
        int offset = sizeof(int);
        for (int index = 0; index < count; index++)
        {
            int length = ElementLength(payload[offset..], codec, fieldName, index, "element");
            T value = Decode(codec, payload.Slice(offset, length), fieldName, index, "element");
            offset = checked(offset + length);
            if (!values.Add(value))
                throw Malformed(fieldName, $"element {index} is a duplicate");
            ordered[index] = value;
        }
        RequireConsumed(payload, offset, fieldName);
        return new CachedSet<T>(false, values, ordered);
    }

    private static int ParseCount(
        ReadOnlySpan<byte> payload,
        ScriptCachedDynamicField field,
        string fieldName,
        out bool isNull)
    {
        if (payload.Length < sizeof(int))
            throw Malformed(fieldName, "payload is missing its count prefix");
        int count = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(payload);
        if (count < -1 || count > ScriptPacketWire.MaxCollectionElements)
            throw Malformed(fieldName, $"payload has invalid count {count}");
        isNull = count == -1;
        bool flaggedNull = (field.Flags & ScriptDynamicFieldFlags.IsNull) != 0;
        if (isNull != flaggedNull)
            throw Malformed(fieldName, "IsNull metadata disagrees with the authoritative payload");
        if (isNull && payload.Length != sizeof(int))
            throw Malformed(fieldName, "null payload has trailing bytes");
        return isNull ? 0 : count;
    }

    private static int ElementLength<T>(
        ReadOnlySpan<byte> payload,
        ScriptCollectionCodec<T> codec,
        string fieldName,
        int index,
        string role)
    {
        try
        {
            return codec.GetStandaloneLength(payload);
        }
        catch (Exception error) when (error is InvalidOperationException or OverflowException)
        {
            throw Malformed(fieldName, $"{role} {index} is invalid", error);
        }
    }

    private static T Decode<T>(
        ScriptCollectionCodec<T> codec,
        ReadOnlySpan<byte> payload,
        string fieldName,
        int index,
        string role)
    {
        try
        {
            return codec.Decode(payload);
        }
        catch (Exception error) when (error is InvalidOperationException or OverflowException)
        {
            throw Malformed(fieldName, $"{role} {index} cannot be decoded", error);
        }
    }

    private static void RequireConsumed(ReadOnlySpan<byte> payload, int offset, string fieldName)
    {
        if (offset != payload.Length)
            throw Malformed(fieldName, $"payload has {payload.Length - offset} trailing bytes");
    }

    private void WriteSequence<T>(
        uint fieldId,
        IReadOnlyList<T> values,
        ScriptCollectionCodec<T> codec)
    {
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream);
        writer.Write(values.Count);
        for (int index = 0; index < values.Count; index++)
            writer.Write(codec.Encode(values[index]));
        writer.Flush();
        _owner.OwnerCache.WriteDynamic(fieldId, stream.GetBuffer().AsSpan(0, checked((int)stream.Length)));
    }

    private void WriteDictionary<TKey, TValue>(
        uint fieldId,
        Dictionary<TKey, TValue> values,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        var encoded = new (byte[] Key, byte[] Value)[values.Count];
        int index = 0;
        foreach ((TKey key, TValue value) in values)
            encoded[index++] = (keyCodec.Encode(key), valueCodec.Encode(value));
        Array.Sort(encoded, static (left, right) => left.Key.AsSpan().SequenceCompareTo(right.Key));
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream);
        writer.Write(encoded.Length);
        foreach ((byte[] key, byte[] value) in encoded)
        {
            writer.Write(key);
            writer.Write(value);
        }
        writer.Flush();
        _owner.OwnerCache.WriteDynamic(fieldId, stream.GetBuffer().AsSpan(0, checked((int)stream.Length)));
    }

    private void WriteSet<T>(
        uint fieldId,
        HashSet<T> values,
        ScriptCollectionCodec<T> codec)
    {
        byte[][] encoded = values.Select(codec.Encode).ToArray();
        Array.Sort(encoded, static (left, right) => left.AsSpan().SequenceCompareTo(right));
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream);
        writer.Write(encoded.Length);
        foreach (byte[] value in encoded)
            writer.Write(value);
        writer.Flush();
        _owner.OwnerCache.WriteDynamic(fieldId, stream.GetBuffer().AsSpan(0, checked((int)stream.Length)));
    }

    private static TCollection RequirePresent<TCollection>(
        TCollection collection,
        string fieldName)
        where TCollection : ICachedCollection
    {
        if (collection.IsNull)
            throw new NullReferenceException($"Collection field '{fieldName}' is null.");
        return collection;
    }

    private static void RequireIndex(int index, int count)
    {
        if ((uint)index >= (uint)count)
            throw new ArgumentOutOfRangeException(nameof(index));
    }

    private static InvalidDataException Malformed(
        string fieldName,
        string detail,
        Exception? inner = null)
        => new($"Dynamic collection field '{fieldName}' is malformed: {detail}.", inner);
}
