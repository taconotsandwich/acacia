using System.Collections;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

public sealed class AcaciaScriptHashSet<T> : ISet<T>, IReadOnlySet<T>, ICollection, IScriptCollectionView
{
    private readonly IScriptCollectionStorageBackend _storage;
    private readonly uint _fieldId;
    private readonly string _name;
    private readonly ScriptCollectionCodec<T> _codec;
    private readonly IEqualityComparer<T> _comparer;

    internal AcaciaScriptHashSet(
        AcaciaScript owner,
        uint fieldId,
        string name,
        ScriptCollectionCodec<T> codec)
        : this(AcaciaScriptCollectionStorageBackend.For(owner), fieldId, name, codec)
    {
    }

    internal AcaciaScriptHashSet(
        IScriptCollectionStorageBackend storage,
        uint fieldId,
        string name,
        ScriptCollectionCodec<T> codec)
    {
        ArgumentNullException.ThrowIfNull(storage);
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        ArgumentNullException.ThrowIfNull(codec);
        _storage = storage;
        _fieldId = fieldId;
        _name = name;
        _codec = codec;
        _comparer = codec.CreateGuardedComparer(storage.RequireThread);
    }

    public int Count => _storage.GetHashSetCount(_fieldId, _name, _codec);

    bool IScriptCollectionView.IsFieldNull => _storage.IsHashSetNull(_fieldId, _name, _codec);

    public bool IsReadOnly => false;

    public IEqualityComparer<T> Comparer => _comparer;

    bool ICollection.IsSynchronized => false;

    object ICollection.SyncRoot => this;

    public bool Add(T item) => _storage.AddHashSetElement(_fieldId, _name, _codec, item);

    void ICollection<T>.Add(T item) => Add(item);

    public bool Remove(T item) => _storage.RemoveHashSetElement(_fieldId, _name, _codec, item);

    public bool Contains(T item) => _storage.HashSetContains(_fieldId, _name, _codec, item);

    public void Clear() => _storage.ClearHashSet(_fieldId, _name, _codec);

    public void CopyTo(T[] array) => CopyTo(array, 0, Count);

    public void CopyTo(T[] array, int arrayIndex) => CopyTo(array, arrayIndex, Count);

    public void CopyTo(T[] array, int arrayIndex, int count)
    {
        if (array == null)
            throw new ArgumentNullException(nameof(array));
        if (arrayIndex < 0)
            throw new ArgumentOutOfRangeException(nameof(arrayIndex));
        if (count < 0 || count > Count)
            throw new ArgumentOutOfRangeException(nameof(count));
        if (array.Length - arrayIndex < count)
            throw new ArgumentException("Destination array is not long enough.", nameof(array));

        int copied = 0;
        foreach (T item in this)
        {
            if (copied == count)
                break;
            array[arrayIndex + copied++] = item;
        }
    }

    void ICollection.CopyTo(Array array, int index)
    {
        ValidateNonGenericCopyTo(array, index, Count);
        if (array is T[] typed)
        {
            try
            {
                CopyTo(typed, index);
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
                foreach (T item in this)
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

    public int RemoveWhere(Predicate<T> match)
    {
        if (match == null)
            throw new ArgumentNullException(nameof(match));
        T[] snapshot = SnapshotCurrent();
        int removed = 0;
        foreach (T item in snapshot)
        {
            if (match(item) && Remove(item))
                removed++;
        }
        return removed;
    }

    public bool TryGetValue(T equalValue, out T actualValue)
    {
        IEqualityComparer<T> comparer = Comparer;
        foreach (T item in this)
        {
            if (comparer.Equals(item, equalValue))
            {
                actualValue = item;
                return true;
            }
        }
        actualValue = default!;
        return false;
    }

    public void UnionWith(IEnumerable<T> other)
    {
        HashSet<T> otherSet = Snapshot(other);
        foreach (T item in otherSet)
            Add(item);
    }

    public void IntersectWith(IEnumerable<T> other)
    {
        if (ReferenceEquals(other, this))
            return;
        HashSet<T> otherSet = Snapshot(other);
        foreach (T item in SnapshotCurrent())
        {
            if (!otherSet.Contains(item))
                Remove(item);
        }
    }

    public void ExceptWith(IEnumerable<T> other)
    {
        if (ReferenceEquals(other, this))
        {
            Clear();
            return;
        }
        HashSet<T> otherSet = Snapshot(other);
        foreach (T item in otherSet)
            Remove(item);
    }

    public void SymmetricExceptWith(IEnumerable<T> other)
    {
        if (ReferenceEquals(other, this))
        {
            Clear();
            return;
        }
        HashSet<T> otherSet = Snapshot(other);
        foreach (T item in otherSet)
        {
            if (!Remove(item))
                Add(item);
        }
    }

    public bool IsSubsetOf(IEnumerable<T> other)
    {
        HashSet<T> otherSet = Snapshot(other);
        foreach (T item in this)
        {
            if (!otherSet.Contains(item))
                return false;
        }
        return true;
    }

    public bool IsProperSubsetOf(IEnumerable<T> other)
    {
        HashSet<T> otherSet = Snapshot(other);
        return Count < otherSet.Count && IsSubsetOf(otherSet);
    }

    public bool IsSupersetOf(IEnumerable<T> other)
    {
        if (other == null)
            throw new ArgumentNullException(nameof(other));
        foreach (T item in other)
        {
            if (!Contains(item))
                return false;
        }
        return true;
    }

    public bool IsProperSupersetOf(IEnumerable<T> other)
    {
        HashSet<T> otherSet = Snapshot(other);
        return Count > otherSet.Count && IsSupersetOf(otherSet);
    }

    public bool Overlaps(IEnumerable<T> other)
    {
        if (other == null)
            throw new ArgumentNullException(nameof(other));
        foreach (T item in other)
        {
            if (Contains(item))
                return true;
        }
        return false;
    }

    public bool SetEquals(IEnumerable<T> other)
    {
        HashSet<T> otherSet = Snapshot(other);
        return Count == otherSet.Count && IsSubsetOf(otherSet);
    }

    public Enumerator GetEnumerator() => new(this);

    IEnumerator<T> IEnumerable<T>.GetEnumerator() => new Enumerator(this);

    IEnumerator IEnumerable.GetEnumerator() => new Enumerator(this);

    internal ulong FieldVersion => _storage.GetHashCollectionVersion(_fieldId, _name);

    internal T GetElement(int index) => _storage.GetHashSetElement(_fieldId, _name, _codec, index);

    private HashSet<T> Snapshot(IEnumerable<T> source)
    {
        if (source == null)
            throw new ArgumentNullException(nameof(source));
        return new HashSet<T>(source, Comparer);
    }

    private T[] SnapshotCurrent()
    {
        int count = Count;
        var snapshot = new T[count];
        CopyTo(snapshot);
        return snapshot;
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

    public struct Enumerator : IEnumerator<T>
    {
        private readonly AcaciaScriptHashSet<T> _set;
        private readonly ulong _version;
        private int _index;
        private T _current;
        private bool _hasCurrent;

        internal Enumerator(AcaciaScriptHashSet<T> set)
        {
            _set = set;
            _version = set.FieldVersion;
            _index = 0;
            _current = default!;
            _hasCurrent = false;
        }

        public readonly T Current => _current;

        readonly object? IEnumerator.Current
        {
            get
            {
                RequireCurrent();
                return _current;
            }
        }

        public bool MoveNext()
        {
            CheckVersion();
            if ((uint)_index < (uint)_set.Count)
            {
                _current = _set.GetElement(_index++);
                _hasCurrent = true;
                return true;
            }
            _current = default!;
            _hasCurrent = false;
            return false;
        }

        void IEnumerator.Reset()
        {
            CheckVersion();
            _index = 0;
            _current = default!;
            _hasCurrent = false;
        }

        public readonly void Dispose()
        {
        }

        private readonly void CheckVersion()
        {
            if (_version != _set.FieldVersion)
                throw new InvalidOperationException(
                    "Collection was modified; enumeration operation may not execute.");
        }

        private readonly void RequireCurrent()
        {
            if (!_hasCurrent)
                throw new InvalidOperationException("Enumeration has not started or has already finished.");
        }
    }
}
