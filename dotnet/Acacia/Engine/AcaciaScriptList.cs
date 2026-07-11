using System.Collections;
using System.Collections.Generic;

namespace Acacia.Engine;

/// <summary>
/// A live <see cref="IList{T}"/> view over a woven <c>List&lt;T&gt;</c> script
/// field whose authoritative storage is the entity's native
/// <c>DynamicScriptFields</c> payload. There is no managed backing list: every
/// member reads or writes native storage element-by-element, so the value
/// survives an ALC hot-reload in native ECS storage and reflects any change
/// another system makes to the same field.
/// </summary>
/// <remarks>
/// <para>
/// The IL field weaver rewrites each <c>ldfld</c> of a woven list field into a
/// call to a per-field getter that returns the bound shim, and redirects the
/// <c>List&lt;T&gt;</c> member calls on it to this type's identically-signatured
/// members. A field used as an <see cref="IEnumerable{T}"/> (LINQ) or any other
/// interface the shim implements keeps working because the shim <em>is</em> that
/// interface; a whole-field assignment (<c>field = new List&lt;T&gt;{ ... }</c>,
/// <c>field = null</c>) is rewritten to a whole-payload replace. This is never
/// authored API — game code sees a plain <c>List&lt;T&gt;</c> field.
/// </para>
/// <para>
/// Element coverage matches the woven array element layer: the fixed-width
/// unmanaged scalars (numeric, bool, enum, char) and <see cref="string"/>. A
/// single unconstrained <typeparamref name="T"/> serves both because the value
/// path marshals through <c>System.Runtime.CompilerServices.Unsafe</c>, which has
/// no <c>unmanaged</c> constraint; the string path is selected at construction
/// and the value path is unreachable (though still compiled) for a string list.
/// </para>
/// <para>
/// Enumeration is invalidation-checked like <see cref="List{T}"/>: an enumerator
/// captures the field's native change stamp and every <c>MoveNext</c> re-reads it,
/// throwing <see cref="InvalidOperationException"/> if the list was mutated. Note
/// that, unlike <see cref="List{T}"/>, an indexer <em>set</em> also restamps the
/// field, so replacing an element mid-enumeration invalidates the enumerator — a
/// deliberately conservative, sound choice given the native storage has no
/// separate structural-version counter.
/// </para>
/// </remarks>
/// <typeparam name="T">
/// The element type: a fixed-width unmanaged scalar or <see cref="string"/>.
/// </typeparam>
public sealed class AcaciaScriptList<T> : IList<T>, IReadOnlyList<T>, IList
{
    private readonly AcaciaScript _owner;
    private readonly string _name;
    private readonly byte _elementTag;
    private readonly bool _isStringElement;

    /// <summary>
    /// Materialize an element from its stored 16-byte GUID (a reference element:
    /// <see cref="AssetRef{T}"/>, Node, or Component). Null for value/string lists.
    /// </summary>
    private readonly Func<Guid, T>? _refResolve;

    /// <summary>
    /// Extract a reference element's stored 16-byte GUID from the live object. Null
    /// for value/string lists. Paired with <see cref="_refResolve"/>.
    /// </summary>
    private readonly Func<T, Guid>? _refExtract;
    private readonly ScriptCollectionCodec<T>? _aggregateCodec;

    /// <summary>
    /// Bind a shim to one woven value/string list field. Called only by weaver-
    /// generated per-field getters, which bake the field name, element tag, and
    /// string-vs-value discriminant as constants.
    /// </summary>
    internal AcaciaScriptList(AcaciaScript owner, string name, byte elementTag, bool isStringElement)
    {
        _owner = owner;
        _name = name;
        _elementTag = elementTag;
        _isStringElement = isStringElement;
    }

    /// <summary>
    /// Bind a shim to one woven reference list field (element tag 17/18). The
    /// resolve/extract pair marshals each element between its stored 16-byte GUID
    /// and the live object; a constraint-carrying factory on <see cref="AcaciaScript"/>
    /// builds them closed over the concrete element type, so the shim's element type
    /// stays unconstrained. Called only by weaver-generated per-field getters.
    /// </summary>
    internal AcaciaScriptList(AcaciaScript owner, string name, byte elementTag, Func<Guid, T> refResolve, Func<T, Guid> refExtract)
    {
        _owner = owner;
        _name = name;
        _elementTag = elementTag;
        _isStringElement = false;
        _refResolve = refResolve;
        _refExtract = refExtract;
    }

    internal AcaciaScriptList(AcaciaScript owner, string name, ScriptCollectionCodec<T> aggregateCodec)
    {
        _owner = owner;
        _name = name;
        _elementTag = aggregateCodec.Tag;
        _isStringElement = false;
        _aggregateCodec = aggregateCodec;
    }

    /// <summary>True when this shim marshals reference elements through a stored GUID.</summary>
    private bool IsRefElement => _refResolve != null;

    /// <summary>The element count, or a <see cref="NullReferenceException"/> for a null list.</summary>
    public int Count => _owner.ListCount(_name);

    public bool IsReadOnly => false;

    public T this[int index]
    {
        get
        {
            // List<T> (unlike an array) raises ArgumentOutOfRangeException, and the
            // Count read raises NullReferenceException for a null list first.
            if ((uint)index >= (uint)Count)
                throw new ArgumentOutOfRangeException(nameof(index));
            return GetAt(index);
        }
        set
        {
            if ((uint)index >= (uint)Count)
                throw new ArgumentOutOfRangeException(nameof(index));
            SetAt(index, value);
        }
    }

    public void Add(T item) => InsertNative(AppendSentinel, item);

    public void Insert(int index, T item)
    {
        if ((uint)index > (uint)Count)
            throw new ArgumentOutOfRangeException(nameof(index));
        InsertNative(index, item);
    }

    public void RemoveAt(int index)
    {
        if ((uint)index >= (uint)Count)
            throw new ArgumentOutOfRangeException(nameof(index));
        _owner.ListRemoveElement(_name, index, _elementTag);
    }

    public bool Remove(T item)
    {
        int index = IndexOf(item);
        if (index < 0)
            return false;
        _owner.ListRemoveElement(_name, index, _elementTag);
        return true;
    }

    public void Clear()
    {
        // Clear on a null list is a null reference, like List<T>; reading Count
        // surfaces that before the whole-field replace creates an empty payload.
        _ = Count;
        ReplaceAll(System.Array.Empty<T>());
    }

    public bool Contains(T item) => IndexOf(item) >= 0;

    public int IndexOf(T item)
    {
        int count = Count;
        EqualityComparer<T> comparer = EqualityComparer<T>.Default;
        for (int i = 0; i < count; i++)
        {
            if (comparer.Equals(GetAt(i), item))
                return i;
        }

        return -1;
    }

    /// <summary>Copy the whole list to <paramref name="array"/> starting at index 0.</summary>
    public void CopyTo(T[] array) => CopyTo(array, 0);

    public void CopyTo(T[] array, int arrayIndex)
    {
        if (array is null)
            throw new ArgumentNullException(nameof(array));
        if (arrayIndex < 0)
            throw new ArgumentOutOfRangeException(nameof(arrayIndex));
        int count = Count;
        if (array.Length - arrayIndex < count)
            throw new ArgumentException("Destination array is not long enough.", nameof(array));
        for (int i = 0; i < count; i++)
            array[arrayIndex + i] = GetAt(i);
    }

    /// <summary>A fresh array copy of the list's current contents.</summary>
    public T[] ToArray()
    {
        int count = Count;
        var result = new T[count];
        for (int i = 0; i < count; i++)
            result[i] = GetAt(i);
        return result;
    }

    /// <summary>
    /// Append every element of <paramref name="items"/> in one whole-field write,
    /// so growing by a bulk sequence is a single native store rather than a splice
    /// per element.
    /// </summary>
    public void AddRange(IEnumerable<T> items)
    {
        if (items is null)
            throw new ArgumentNullException(nameof(items));

        int count = Count; // Also surfaces a null list as a NullReferenceException.
        var buffer = new List<T>(count);
        for (int i = 0; i < count; i++)
            buffer.Add(GetAt(i));
        buffer.AddRange(items);
        ReplaceAll(buffer.ToArray());
    }

    /// <summary>The value-typed struct enumerator <c>foreach</c> binds to (no boxing).</summary>
    public Enumerator GetEnumerator() => new Enumerator(this);

    IEnumerator<T> IEnumerable<T>.GetEnumerator() => new Enumerator(this);

    IEnumerator IEnumerable.GetEnumerator() => new Enumerator(this);

    // ------------------------------------------------------------------
    // Native element marshaling (string vs. fixed-width value split)
    // ------------------------------------------------------------------

    /// <summary>The append sentinel the native insert reads as "grow at the end".</summary>
    private const int AppendSentinel = -1;

    private T GetAt(int index)
    {
        if (_aggregateCodec != null)
            return _owner.ListGetAggregateElement(_name, index, _aggregateCodec);
        if (IsRefElement)
            return _refResolve!(_owner.ListGetRefElement(_name, index, _elementTag));
        if (_isStringElement)
            return (T)(object?)_owner.ListGetStringElement(_name, index)!;
        return _owner.ListGetValueElement<T>(_name, index, _elementTag);
    }

    private void SetAt(int index, T value)
    {
        if (_aggregateCodec != null)
        {
            _owner.ListSetAggregateElement(_name, index, value, _aggregateCodec);
            return;
        }

        if (IsRefElement)
        {
            _owner.ListSetRefElement(_name, index, _elementTag, _refExtract!(value));
            return;
        }

        if (_isStringElement)
        {
            _owner.ListSetStringElement(_name, index, (string?)(object?)value);
            return;
        }

        _owner.ListSetValueElement(_name, index, _elementTag, value);
    }

    private void InsertNative(int index, T item)
    {
        if (_aggregateCodec != null)
        {
            _owner.ListInsertAggregateElement(_name, index, item, _aggregateCodec);
            return;
        }

        if (IsRefElement)
        {
            _owner.ListInsertRefElement(_name, index, _elementTag, _refExtract!(item));
            return;
        }

        if (_isStringElement)
        {
            _owner.ListInsertStringElement(_name, index, (string?)(object?)item);
            return;
        }

        _owner.ListInsertValueElement(_name, index, _elementTag, item);
    }

    private void ReplaceAll(T[] values)
    {
        if (_aggregateCodec != null)
        {
            _owner.ListReplaceAggregates(_name, values, _aggregateCodec);
            return;
        }

        if (IsRefElement)
        {
            var guids = new Guid[values.Length];
            for (int i = 0; i < values.Length; i++)
                guids[i] = _refExtract!(values[i]);
            _owner.ListReplaceRefs(_name, guids);
            return;
        }

        if (_isStringElement)
        {
            var strings = new string[values.Length];
            for (int i = 0; i < values.Length; i++)
                strings[i] = (string)(object)values[i]!;
            _owner.ListReplaceStrings(_name, strings);
            return;
        }

        _owner.ListReplaceValues(_name, _elementTag, values);
    }

    internal ulong FieldVersion => _owner.ListVersion(_name);

    // ------------------------------------------------------------------
    // Non-generic IList / ICollection (the interfaces List<T> also satisfies)
    // ------------------------------------------------------------------

    bool IList.IsFixedSize => false;

    bool IList.IsReadOnly => false;

    bool ICollection.IsSynchronized => false;

    object ICollection.SyncRoot => this;

    object? IList.this[int index]
    {
        get => this[index];
        set => this[index] = (T)value!;
    }

    int IList.Add(object? value)
    {
        Add((T)value!);
        return Count - 1;
    }

    bool IList.Contains(object? value) => value is T item && Contains(item);

    int IList.IndexOf(object? value) => value is T item ? IndexOf(item) : -1;

    void IList.Insert(int index, object? value) => Insert(index, (T)value!);

    void IList.Remove(object? value)
    {
        if (value is T item)
            Remove(item);
    }

    void ICollection.CopyTo(System.Array array, int index)
    {
        if (array is T[] typed)
        {
            CopyTo(typed, index);
            return;
        }

        if (array is null)
            throw new ArgumentNullException(nameof(array));
        int count = Count;
        for (int i = 0; i < count; i++)
            array.SetValue(GetAt(i), index + i);
    }

    /// <summary>
    /// A forward, invalidation-checked cursor over a live <see cref="AcaciaScriptList{T}"/>.
    /// Mirrors <see cref="List{T}.Enumerator"/>: a value-typed struct so
    /// <c>foreach</c> allocates nothing, throwing <see cref="InvalidOperationException"/>
    /// if the list is mutated during enumeration.
    /// </summary>
    public struct Enumerator : IEnumerator<T>, IEnumerator
    {
        private readonly AcaciaScriptList<T> _list;
        private readonly ulong _version;
        private int _index;
        private T _current;

        internal Enumerator(AcaciaScriptList<T> list)
        {
            _list = list;
            _version = list.FieldVersion;
            _index = 0;
            _current = default!;
        }

        public readonly T Current => _current;

        readonly object? IEnumerator.Current => _current;

        public bool MoveNext()
        {
            AcaciaScriptList<T> list = _list;
            if (_version != list.FieldVersion)
                throw new InvalidOperationException(
                    "Collection was modified; enumeration operation may not execute.");

            if ((uint)_index < (uint)list.Count)
            {
                _current = list.GetAt(_index);
                _index++;
                return true;
            }

            _current = default!;
            return false;
        }

        public void Reset()
        {
            if (_version != _list.FieldVersion)
                throw new InvalidOperationException(
                    "Collection was modified; enumeration operation may not execute.");
            _index = 0;
            _current = default!;
        }

        public readonly void Dispose()
        {
        }
    }
}
