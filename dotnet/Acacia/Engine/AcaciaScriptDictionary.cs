using System.Collections;
using System.Collections.Generic;

namespace Acacia.Engine;

public sealed class AcaciaScriptDictionary<TKey, TValue> :
    IDictionary<TKey, TValue>,
    IReadOnlyDictionary<TKey, TValue>,
    IDictionary
    where TKey : notnull
{
    private readonly AcaciaScript _owner;
    private readonly string _name;
    private readonly ScriptCollectionCodec<TKey> _keyCodec;
    private readonly ScriptCollectionCodec<TValue> _valueCodec;
    private readonly IEqualityComparer<TKey> _comparer;
    private readonly KeyCollection _keys;
    private readonly ValueCollection _values;

    internal AcaciaScriptDictionary(
        AcaciaScript owner,
        string name,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
    {
        _owner = owner;
        _name = name;
        _keyCodec = keyCodec;
        _valueCodec = valueCodec;
        _comparer = keyCodec.CreateGuardedComparer(owner.RequireCollectionThread);
        _keys = new KeyCollection(this);
        _values = new ValueCollection(this);
    }

    public int Count => _owner.DictionaryCount(_name, _keyCodec.Tag, _valueCodec.Tag);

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
            byte[] encodedKey = EncodeKey(key);
            byte[] encodedValue = _valueCodec.Encode(value);
            _owner.DictionaryUpsert(
                _name,
                _keyCodec.Tag,
                _valueCodec.Tag,
                encodedKey,
                encodedValue,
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
        byte[] encodedKey = EncodeKey(key);
        byte[] encodedValue = _valueCodec.Encode(value);
        DictionaryWriteResult result = _owner.DictionaryUpsert(
            _name,
            _keyCodec.Tag,
            _valueCodec.Tag,
            encodedKey,
            encodedValue,
            addOnly: true);
        return result == DictionaryWriteResult.Inserted;
    }

    void IDictionary.Add(object key, object? value) => Add(CastKey(key), CastValue<TValue>(value, nameof(value)));

    public bool ContainsKey(TKey key)
        => _owner.DictionaryTryGet(
            _name,
            _keyCodec.Tag,
            _valueCodec.Tag,
            EncodeKey(key),
            out _);

    public bool ContainsValue(TValue value) => _values.Contains(value);

    public bool TryGetValue(TKey key, out TValue value)
    {
        if (_owner.DictionaryTryGet(
                _name,
                _keyCodec.Tag,
                _valueCodec.Tag,
                EncodeKey(key),
                out byte[] encodedValue))
        {
            value = _valueCodec.Decode(encodedValue);
            return true;
        }

        value = default!;
        return false;
    }

    public bool Remove(TKey key)
        => _owner.DictionaryRemove(_name, _keyCodec.Tag, _valueCodec.Tag, EncodeKey(key));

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

    public void Clear() => _owner.DictionaryClear(_name, _keyCodec.Tag, _valueCodec.Tag);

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
        ValidateNonGenericCopyTo(array, index, Count);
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

    internal ulong FieldVersion => _owner.CollectionVersion(_name);

    internal KeyValuePair<TKey, TValue> GetEntry(int index)
    {
        (byte[] key, byte[] value) = _owner.DictionaryEntry(
            _name,
            _keyCodec.Tag,
            _valueCodec.Tag,
            index);
        return new KeyValuePair<TKey, TValue>(_keyCodec.Decode(key), _valueCodec.Decode(value));
    }

    private byte[] EncodeKey(TKey key)
    {
        if (_keyCodec.IsAggregate || _valueCodec.IsAggregate)
            _owner.RequireCollectionThread();
        if (key is null)
            throw new ArgumentNullException(nameof(key));
        return _keyCodec.Encode(key);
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

    private static void ValidateCopyTo<T>(T[]? array, int index, int count)
    {
        if (array == null)
            throw new ArgumentNullException(nameof(array));
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index));
        if (array.Length - index < count)
            throw new ArgumentException("Destination array is not long enough.", nameof(array));
    }

    private static void ValidateNonGenericCopyTo(Array? array, int index, int count)
    {
        if (array == null)
            throw new ArgumentNullException(nameof(array));
        if (array.Rank != 1)
            throw new ArgumentException("Only single-dimensional arrays are supported.", nameof(array));
        if (array.GetLowerBound(0) != 0)
            throw new ArgumentException("Non-zero lower-bound arrays are not supported.", nameof(array));
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index));
        if (array.Length - index < count)
            throw new ArgumentException("Destination array is not long enough.", nameof(array));
    }

    public struct Enumerator : IEnumerator<KeyValuePair<TKey, TValue>>, IDictionaryEnumerator
    {
        private readonly AcaciaScriptDictionary<TKey, TValue> _dictionary;
        private readonly ulong _version;
        private readonly bool _dictionaryEntryMode;
        private int _index;
        private KeyValuePair<TKey, TValue> _current;
        private bool _hasCurrent;

        internal Enumerator(
            AcaciaScriptDictionary<TKey, TValue> dictionary,
            bool dictionaryEntryMode = false)
        {
            _dictionary = dictionary;
            _version = dictionary.FieldVersion;
            _dictionaryEntryMode = dictionaryEntryMode;
            _index = 0;
            _current = default;
            _hasCurrent = false;
        }

        public readonly KeyValuePair<TKey, TValue> Current => _current;

        readonly object IEnumerator.Current
        {
            get
            {
                RequireCurrent();
                return _dictionaryEntryMode ? new DictionaryEntry(_current.Key!, _current.Value) : _current;
            }
        }

        readonly DictionaryEntry IDictionaryEnumerator.Entry
        {
            get
            {
                RequireCurrent();
                return new DictionaryEntry(_current.Key!, _current.Value);
            }
        }

        readonly object IDictionaryEnumerator.Key
        {
            get
            {
                RequireCurrent();
                return _current.Key!;
            }
        }

        readonly object? IDictionaryEnumerator.Value
        {
            get
            {
                RequireCurrent();
                return _current.Value;
            }
        }

        public bool MoveNext()
        {
            CheckVersion();
            if ((uint)_index < (uint)_dictionary.Count)
            {
                _current = _dictionary.GetEntry(_index++);
                _hasCurrent = true;
                return true;
            }
            _current = default;
            _hasCurrent = false;
            return false;
        }

        void IEnumerator.Reset()
            => Reset();

        internal void Reset()
        {
            CheckVersion();
            _index = 0;
            _current = default;
            _hasCurrent = false;
        }

        public readonly void Dispose()
        {
        }

        private readonly void CheckVersion()
        {
            if (_version != _dictionary.FieldVersion)
                throw new InvalidOperationException(
                    "Collection was modified; enumeration operation may not execute.");
        }

        internal readonly void RequireCurrent()
        {
            if (!_hasCurrent)
                throw new InvalidOperationException("Enumeration has not started or has already finished.");
        }
    }

    public sealed class KeyCollection : ICollection<TKey>, IReadOnlyCollection<TKey>, ICollection
    {
        private readonly AcaciaScriptDictionary<TKey, TValue> _dictionary;

        internal KeyCollection(AcaciaScriptDictionary<TKey, TValue> dictionary) => _dictionary = dictionary;

        public int Count => _dictionary.Count;

        bool ICollection<TKey>.IsReadOnly => true;

        bool ICollection.IsSynchronized => false;

        object ICollection.SyncRoot => _dictionary;

        public bool Contains(TKey item) => _dictionary.ContainsKey(item);

        public void CopyTo(TKey[] array, int arrayIndex)
        {
            ValidateCopyTo(array, arrayIndex, Count);
            int target = arrayIndex;
            foreach (TKey key in this)
                array[target++] = key;
        }

        void ICollection.CopyTo(Array array, int index)
        {
            ValidateNonGenericCopyTo(array, index, Count);
            if (array is TKey[] keys)
            {
                try
                {
                    CopyTo(keys, index);
                }
                catch (ArrayTypeMismatchException exception)
                {
                    throw new ArgumentException("Invalid array type.", nameof(array), exception);
                }
                return;
            }
            if (array is object?[] objects)
            {
                try
                {
                    foreach (TKey key in this)
                        objects[index++] = key;
                }
                catch (ArrayTypeMismatchException exception)
                {
                    throw new ArgumentException("Invalid array type.", nameof(array), exception);
                }
                return;
            }
            throw new ArgumentException("Invalid array type.", nameof(array));
        }

        void ICollection<TKey>.Add(TKey item) => ThrowReadOnly();

        void ICollection<TKey>.Clear() => ThrowReadOnly();

        bool ICollection<TKey>.Remove(TKey item)
        {
            ThrowReadOnly();
            return false;
        }

        public Enumerator GetEnumerator() => new(_dictionary);

        IEnumerator<TKey> IEnumerable<TKey>.GetEnumerator() => new Enumerator(_dictionary);

        IEnumerator IEnumerable.GetEnumerator() => new Enumerator(_dictionary);

        private static void ThrowReadOnly() => throw new NotSupportedException("Collection is read-only.");

        public struct Enumerator : IEnumerator<TKey>
        {
            private AcaciaScriptDictionary<TKey, TValue>.Enumerator _inner;

            internal Enumerator(AcaciaScriptDictionary<TKey, TValue> dictionary)
                => _inner = new AcaciaScriptDictionary<TKey, TValue>.Enumerator(dictionary);

            public readonly TKey Current => _inner.Current.Key;

            readonly object? IEnumerator.Current
            {
                get
                {
                    _inner.RequireCurrent();
                    return Current;
                }
            }

            public bool MoveNext() => _inner.MoveNext();

            void IEnumerator.Reset() => _inner.Reset();

            public readonly void Dispose()
            {
            }
        }
    }

    public sealed class ValueCollection : ICollection<TValue>, IReadOnlyCollection<TValue>, ICollection
    {
        private readonly AcaciaScriptDictionary<TKey, TValue> _dictionary;

        internal ValueCollection(AcaciaScriptDictionary<TKey, TValue> dictionary) => _dictionary = dictionary;

        public int Count => _dictionary.Count;

        bool ICollection<TValue>.IsReadOnly => true;

        bool ICollection.IsSynchronized => false;

        object ICollection.SyncRoot => _dictionary;

        public bool Contains(TValue item)
        {
            EqualityComparer<TValue> comparer = EqualityComparer<TValue>.Default;
            foreach (TValue value in this)
            {
                if (comparer.Equals(value, item))
                    return true;
            }
            return false;
        }

        public void CopyTo(TValue[] array, int arrayIndex)
        {
            ValidateCopyTo(array, arrayIndex, Count);
            int target = arrayIndex;
            foreach (TValue value in this)
                array[target++] = value;
        }

        void ICollection.CopyTo(Array array, int index)
        {
            ValidateNonGenericCopyTo(array, index, Count);
            if (array is TValue[] values)
            {
                try
                {
                    CopyTo(values, index);
                }
                catch (ArrayTypeMismatchException exception)
                {
                    throw new ArgumentException("Invalid array type.", nameof(array), exception);
                }
                return;
            }
            if (array is object?[] objects)
            {
                try
                {
                    foreach (TValue value in this)
                        objects[index++] = value;
                }
                catch (ArrayTypeMismatchException exception)
                {
                    throw new ArgumentException("Invalid array type.", nameof(array), exception);
                }
                return;
            }
            throw new ArgumentException("Invalid array type.", nameof(array));
        }

        void ICollection<TValue>.Add(TValue item) => ThrowReadOnly();

        void ICollection<TValue>.Clear() => ThrowReadOnly();

        bool ICollection<TValue>.Remove(TValue item)
        {
            ThrowReadOnly();
            return false;
        }

        public Enumerator GetEnumerator() => new(_dictionary);

        IEnumerator<TValue> IEnumerable<TValue>.GetEnumerator() => new Enumerator(_dictionary);

        IEnumerator IEnumerable.GetEnumerator() => new Enumerator(_dictionary);

        private static void ThrowReadOnly() => throw new NotSupportedException("Collection is read-only.");

        public struct Enumerator : IEnumerator<TValue>
        {
            private AcaciaScriptDictionary<TKey, TValue>.Enumerator _inner;

            internal Enumerator(AcaciaScriptDictionary<TKey, TValue> dictionary)
                => _inner = new AcaciaScriptDictionary<TKey, TValue>.Enumerator(dictionary);

            public readonly TValue Current => _inner.Current.Value;

            readonly object? IEnumerator.Current
            {
                get
                {
                    _inner.RequireCurrent();
                    return Current;
                }
            }

            public bool MoveNext() => _inner.MoveNext();

            void IEnumerator.Reset() => _inner.Reset();

            public readonly void Dispose()
            {
            }
        }
    }
}

internal enum DictionaryWriteResult
{
    Inserted,
    Replaced,
    AlreadyExists,
}
