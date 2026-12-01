using System.Collections;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public sealed partial class AcaciaScriptDictionary<TKey, TValue> :
    IDictionary<TKey, TValue>,
    IReadOnlyDictionary<TKey, TValue>,
    IDictionary,
    IScriptCollectionView
    where TKey : notnull
{
    private readonly IScriptCollectionStorageBackend _storage;
    private readonly uint _fieldId;
    private readonly string _name;
    private readonly ScriptCollectionCodec<TKey> _keyCodec;
    private readonly ScriptCollectionCodec<TValue> _valueCodec;
    private readonly IEqualityComparer<TKey> _comparer;
    private readonly KeyCollection _keys;
    private readonly ValueCollection _values;

    internal AcaciaScriptDictionary(
        AcaciaScript owner,
        uint fieldId,
        string name,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        : this(AcaciaScriptCollectionStorageBackend.For(owner), fieldId, name, keyCodec, valueCodec)
    {
    }

    internal AcaciaScriptDictionary(
        IScriptCollectionStorageBackend storage,
        uint fieldId,
        string name,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
    {
        ArgumentNullException.ThrowIfNull(storage);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentNullException.ThrowIfNull(keyCodec);
        ArgumentNullException.ThrowIfNull(valueCodec);
        _storage = storage;
        _fieldId = fieldId;
        _name = name;
        _keyCodec = keyCodec;
        _valueCodec = valueCodec;
        _comparer = keyCodec.CreateGuardedComparer(storage.RequireThread);
        _keys = new KeyCollection(this);
        _values = new ValueCollection(this);
    }

    public int Count => _storage.GetDictionaryCount(_fieldId, _name, _keyCodec, _valueCodec);

    bool IScriptCollectionView.IsFieldNull =>
        _storage.IsDictionaryNull(_fieldId, _name, _keyCodec, _valueCodec);

    public bool IsReadOnly => false;

    public IEqualityComparer<TKey> Comparer => _comparer;

    public KeyCollection Keys => _keys;

    public ValueCollection Values => _values;

    ICollection<TKey> IDictionary<TKey, TValue>.Keys => _keys;

    ICollection<TValue> IDictionary<TKey, TValue>.Values => _values;

    IEnumerable<TKey> IReadOnlyDictionary<TKey, TValue>.Keys => _keys;

    IEnumerable<TValue> IReadOnlyDictionary<TKey, TValue>.Values => _values;

    ICollection IDictionary.Keys => _keys;

    ICollection IDictionary.Values => _values;

    public TValue this[TKey key]
    {
        get
        {
            if (TryGetValue(key, out TValue? value))
                return value;
            throw new KeyNotFoundException("The given key was not present in the dictionary.");
        }
        set
        {
            ValidateKey(key);
            _storage.UpsertDictionary(
                _fieldId,
                _name,
                _keyCodec,
                _valueCodec,
                key,
                value,
                addOnly: false);
        }
    }

    object? IDictionary.this[object key]
    {
        get
        {
            if (!IsCompatibleKey(key))
                return null;
            return TryGetValue((TKey)key, out TValue? value) ? value : null;
        }
        set
        {
            TKey typedKey = CastKey(key);
            TValue typedValue = CastValue<TValue>(value, nameof(value));
            this[typedKey] = typedValue;
        }
    }

    public void Add(TKey key, TValue value)
    {
        if (!TryAdd(key, value))
            throw new ArgumentException("An item with the same key has already been added.", nameof(key));
    }

    public bool TryAdd(TKey key, TValue value)
    {
        ValidateKey(key);
        DictionaryWriteResult result = _storage.UpsertDictionary(
            _fieldId,
            _name,
            _keyCodec,
            _valueCodec,
            key,
            value,
            addOnly: true);
        return result == DictionaryWriteResult.Inserted;
    }

    void IDictionary.Add(object key, object? value) => Add(CastKey(key), CastValue<TValue>(value, nameof(value)));

    public bool ContainsKey(TKey key)
    {
        ValidateKey(key);
        return _storage.TryGetDictionaryValue(
            _fieldId,
            _name,
            _keyCodec,
            _valueCodec,
            key,
            out _);
    }

    public bool ContainsValue(TValue value) => _values.Contains(value);

    public bool TryGetValue(TKey key, out TValue value)
    {
        ValidateKey(key);
        return _storage.TryGetDictionaryValue(
            _fieldId,
            _name,
            _keyCodec,
            _valueCodec,
            key,
            out value);
    }

    public bool Remove(TKey key)
    {
        ValidateKey(key);
        return _storage.RemoveDictionaryValue(_fieldId, _name, _keyCodec, _valueCodec, key);
    }

    public bool Remove(TKey key, out TValue value)
    {
        if (!TryGetValue(key, out value))
            return false;
        if (Remove(key))
            return true;
        value = default!;
        return false;
    }

    void IDictionary.Remove(object key)
    {
        if (IsCompatibleKey(key))
            Remove((TKey)key);
    }

    bool IDictionary.Contains(object key) => IsCompatibleKey(key) && ContainsKey((TKey)key);

    public void Clear() => _storage.ClearDictionary(_fieldId, _name, _keyCodec, _valueCodec);

    public void Add(KeyValuePair<TKey, TValue> item) => Add(item.Key, item.Value);

    public bool Contains(KeyValuePair<TKey, TValue> item)
        => TryGetValue(item.Key, out TValue? value) &&
           EqualityComparer<TValue>.Default.Equals(value, item.Value);

    public bool Remove(KeyValuePair<TKey, TValue> item)
        => Contains(item) && Remove(item.Key);

    public void CopyTo(KeyValuePair<TKey, TValue>[] array, int arrayIndex)
    {
        ValidateCopyTo(array, arrayIndex, Count);
        int target = arrayIndex;
        foreach (KeyValuePair<TKey, TValue> item in this)
            array[target++] = item;
    }

    void ICollection.CopyTo(Array array, int index)
    {
        ScriptCollectionComparer.ValidateNonGenericCopyTo(array, index, Count);
        if (array is KeyValuePair<TKey, TValue>[] pairs)
        {
            CopyTo(pairs, index);
            return;
        }
        if (array is DictionaryEntry[] entries)
        {
            foreach (KeyValuePair<TKey, TValue> item in this)
                entries[index++] = new DictionaryEntry(item.Key, item.Value);
            return;
        }
        if (array is object?[] objects)
        {
            try
            {
                foreach (KeyValuePair<TKey, TValue> item in this)
                    objects[index++] = item;
            }
            catch (ArrayTypeMismatchException exception)
            {
                throw new ArgumentException("Invalid array type.", nameof(array), exception);
            }
            return;
        }
        throw new ArgumentException("Invalid array type.", nameof(array));
    }

    public Enumerator GetEnumerator() => new(this);

    IEnumerator<KeyValuePair<TKey, TValue>> IEnumerable<KeyValuePair<TKey, TValue>>.GetEnumerator()
        => new Enumerator(this);

    IEnumerator IEnumerable.GetEnumerator() => new Enumerator(this);

    IDictionaryEnumerator IDictionary.GetEnumerator() => new Enumerator(this, dictionaryEntryMode: true);

    bool IDictionary.IsFixedSize => false;

    bool IDictionary.IsReadOnly => false;

    bool ICollection.IsSynchronized => false;

    object ICollection.SyncRoot => this;

    internal ulong FieldVersion => _storage.GetHashCollectionVersion(_fieldId, _name);

    internal KeyValuePair<TKey, TValue> GetEntry(int index)
        => _storage.GetDictionaryEntry(
            _fieldId,
            _name,
            _keyCodec,
            _valueCodec,
            index);

    private void ValidateKey(TKey key)
    {
        if (_keyCodec.IsAggregate || _valueCodec.IsAggregate)
            _storage.RequireThread();
        if (key is null)
            throw new ArgumentNullException(nameof(key));
    }

    private static bool IsCompatibleKey(object? key)
    {
        if (key == null)
            throw new ArgumentNullException(nameof(key));
        return key is TKey;
    }

    private static TKey CastKey(object? key)
    {
        if (key == null)
            throw new ArgumentNullException(nameof(key));
        if (key is TKey typed)
            return typed;
        throw new ArgumentException(
            $"Key is of type {key.GetType().FullName}; expected {typeof(TKey).FullName}.",
            nameof(key));
    }

    private static T CastValue<T>(object? value, string parameterName)
    {
        if (value is T typed)
            return typed;
        if (value == null && default(T) is null)
            return default!;
        throw new ArgumentException(
            $"Value is of type {value?.GetType().FullName ?? "null"}; expected {typeof(T).FullName}.",
            parameterName);
    }
}

internal enum DictionaryWriteResult
{
    Inserted,
    Replaced,
    AlreadyExists,
}
