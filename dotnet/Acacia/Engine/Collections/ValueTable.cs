using System.Buffers;

namespace Acacia.Engine.Collections;

/// <summary>
/// The managed values of a native spatial container. The native side indexes each element by its
/// bounds and stores only a <c>ulong</c> id; this table maps that id back to the element's value,
/// so a container holds any <typeparamref name="T"/>, reference types included. An id stays with
/// its element through moves and rebuilds and is reused once the element is removed.
/// </summary>
internal sealed class ValueTable<T>
{
    private readonly List<T> _values = [];
    private readonly Stack<ulong> _free = new();

    internal ValueTable() => Lookup = Get;

    /// <summary><see cref="Get"/> as one delegate, created once, for query result conversion.</summary>
    internal NativeQuery.Convert<ulong, T> Lookup { get; }

    /// <summary>Store <paramref name="value"/> and return the id the native element carries.</summary>
    internal ulong Add(T value)
    {
        if (_free.TryPop(out ulong id))
        {
            _values[(int)id] = value;
            return id;
        }
        _values.Add(value);
        return (ulong)(_values.Count - 1);
    }

    /// <summary>The value behind <paramref name="id"/>.</summary>
    internal T Get(ulong id) => _values[(int)id];

    /// <summary>Release <paramref name="id"/> for reuse and return the value it held.</summary>
    internal T Take(ulong id)
    {
        T value = _values[(int)id];
        _values[(int)id] = default!;
        _free.Push(id);
        return value;
    }

    /// <summary>Forget every value.</summary>
    internal void Clear()
    {
        _values.Clear();
        _free.Clear();
    }

    /// <summary>
    /// A native batch insert: takes <paramref name="count"/> native bounds and ids as parallel arrays
    /// and returns nonzero when it inserted them all.
    /// </summary>
    internal delegate byte NativeBatchInsert(ulong handle, IntPtr bounds, IntPtr ids, int count);

    /// <summary>
    /// Store every value of <paramref name="elements"/> and hand their bounds and ids to
    /// <paramref name="insert"/>, which inserts all of them or none. The ids are released again
    /// when it inserts none.
    /// </summary>
    /// <exception cref="InvalidOperationException">The native insert refused the batch.</exception>
    internal unsafe void InsertBatch<TBounds, TNative>(
        NativeCollectionHandle handle,
        string ownerType,
        ReadOnlySpan<(TBounds Bounds, T Value)> elements,
        Func<TBounds, TNative> toNative,
        NativeBatchInsert insert
    )
        where TNative : unmanaged
    {
        ulong raw = handle.Acquire(ownerType, out bool retained);
        TNative[] bounds = ArrayPool<TNative>.Shared.Rent(elements.Length);
        ulong[] ids = ArrayPool<ulong>.Shared.Rent(elements.Length);
        try
        {
            for (int i = 0; i < elements.Length; i++)
                bounds[i] = toNative(elements[i].Bounds);
            for (int i = 0; i < elements.Length; i++)
                ids[i] = Add(elements[i].Value);
            byte inserted;
            fixed (TNative* pBounds = bounds)
            fixed (ulong* pIds = ids)
                inserted = insert(raw, (IntPtr)pBounds, (IntPtr)pIds, elements.Length);
            if (inserted == 0)
            {
                for (int i = 0; i < elements.Length; i++)
                    Take(ids[i]);
                throw new InvalidOperationException($"{ownerType}.InsertBatch failed in native code.");
            }
        }
        finally
        {
            ArrayPool<ulong>.Shared.Return(ids);
            ArrayPool<TNative>.Shared.Return(bounds);
            if (retained)
                handle.DangerousRelease();
        }
    }
}
