using System.Collections;
using System.Collections.Generic;

namespace Acacia.Engine;

public sealed partial class AcaciaScriptDictionary<TKey, TValue> {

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
