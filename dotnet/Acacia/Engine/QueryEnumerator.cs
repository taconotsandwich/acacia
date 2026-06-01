using System.Diagnostics;

namespace Acacia.Engine;

/// <summary>
/// Zero-copy batched query over archetypes matching two component types.
/// Each iteration yields one archetype chunk with <see cref="Column1"/> and
/// <see cref="Column2"/> as <see cref="Span{T}"/> views directly into engine
/// memory. Must be disposed before the next world mutation.
/// <code>
/// using var query = Ecs.Query&lt;Transform3D, Rigidbody3D&gt;();
/// foreach (var chunk in query) {
///     for (int i = 0; i &lt; chunk.Column1.Length; i++) {
///         ref var transform = ref chunk.Column1[i];
///         ref readonly var rb = ref chunk.Column2[i];
///     }
/// }
/// </code>
/// </summary>
internal ref struct ArchetypeQuery<T1, T2>
    where T1 : unmanaged
    where T2 : unmanaged
{
    private uint _handle;
    // Shared between original and copy (from GetEnumerator) so that when
    // foreach disposes the copy, the original's subsequent Dispose is a no-op.
    private bool[] _alive;

    internal ArchetypeQuery(uint handle)
    {
        _handle = handle;
        _alive = new bool[] { true };
    }

    /// <summary>Returns self for foreach support.</summary>
    public ArchetypeQuery<T1, T2> GetEnumerator() => this;

    /// <summary>The first component column of the current archetype chunk.</summary>
    public Span<T1> Column1 { get; private set; }

    /// <summary>The second component column of the current archetype chunk.</summary>
    public Span<T2> Column2 { get; private set; }

    /// <summary>The current chunk (this struct). Access columns via Column1/Column2.</summary>
    public ArchetypeQuery<T1, T2> Current => this;

    /// <summary>Advance to the next matching archetype chunk.</summary>
    public unsafe bool MoveNext()
    {
        if (!_alive[0]) return false;

        const int N = 2;
        nint* ptrs = stackalloc nint[N];
        uint* sizes = stackalloc uint[N];
        uint count;

        byte hasNext = NativeMethods.acacia_query_next_archetype(
            _handle, (IntPtr)ptrs, (IntPtr)sizes, (IntPtr)(&count));

        if (hasNext == 0) return false;

        ValidateSizes(sizes);

        Column1 = new Span<T1>((void*)ptrs[0], (int)count);
        Column2 = new Span<T2>((void*)ptrs[1], (int)count);
        return true;
    }

    [Conditional("DEBUG")]
    private static unsafe void ValidateSizes(uint* sizes)
    {
        Engine.Debug.Assert((int)sizes[0] == sizeof(T1),
            $"Query column 0 size mismatch: engine has {sizes[0]} bytes, managed expects {sizeof(T1)} bytes for {typeof(T1).Name}");
        Engine.Debug.Assert((int)sizes[1] == sizeof(T2),
            $"Query column 1 size mismatch: engine has {sizes[1]} bytes, managed expects {sizeof(T2)} bytes for {typeof(T2).Name}");
    }

    /// <summary>End the query and release resources.</summary>
    public void Dispose()
    {
        if (_alive[0])
        {
            NativeMethods.acacia_query_end(_handle);
            _alive[0] = false;
        }
    }
}

/// <summary>
/// Zero-copy batched query over archetypes matching three component types.
/// </summary>
internal ref struct ArchetypeQuery<T1, T2, T3>
    where T1 : unmanaged
    where T2 : unmanaged
    where T3 : unmanaged
{
    private uint _handle;
    private bool[] _alive;

    internal ArchetypeQuery(uint handle)
    {
        _handle = handle;
        _alive = new bool[] { true };
    }

    public ArchetypeQuery<T1, T2, T3> GetEnumerator() => this;

    public Span<T1> Column1 { get; private set; }
    public Span<T2> Column2 { get; private set; }
    public Span<T3> Column3 { get; private set; }

    public ArchetypeQuery<T1, T2, T3> Current => this;

    public unsafe bool MoveNext()
    {
        if (!_alive[0]) return false;

        const int N = 3;
        nint* ptrs = stackalloc nint[N];
        uint* sizes = stackalloc uint[N];
        uint count;

        byte hasNext = NativeMethods.acacia_query_next_archetype(
            _handle, (IntPtr)ptrs, (IntPtr)sizes, (IntPtr)(&count));

        if (hasNext == 0) return false;

        ValidateSizes(sizes);

        Column1 = new Span<T1>((void*)ptrs[0], (int)count);
        Column2 = new Span<T2>((void*)ptrs[1], (int)count);
        Column3 = new Span<T3>((void*)ptrs[2], (int)count);
        return true;
    }

    [Conditional("DEBUG")]
    private static unsafe void ValidateSizes(uint* sizes)
    {
        Engine.Debug.Assert((int)sizes[0] == sizeof(T1),
            $"Query column 0 size mismatch: engine has {sizes[0]} bytes, managed expects {sizeof(T1)} bytes for {typeof(T1).Name}");
        Engine.Debug.Assert((int)sizes[1] == sizeof(T2),
            $"Query column 1 size mismatch: engine has {sizes[1]} bytes, managed expects {sizeof(T2)} bytes for {typeof(T2).Name}");
        Engine.Debug.Assert((int)sizes[2] == sizeof(T3),
            $"Query column 2 size mismatch: engine has {sizes[2]} bytes, managed expects {sizeof(T3)} bytes for {typeof(T3).Name}");
    }

    public void Dispose()
    {
        if (_alive[0])
        {
            NativeMethods.acacia_query_end(_handle);
            _alive[0] = false;
        }
    }
}

/// <summary>
/// Zero-copy batched query over archetypes matching four component types.
/// </summary>
internal ref struct ArchetypeQuery<T1, T2, T3, T4>
    where T1 : unmanaged
    where T2 : unmanaged
    where T3 : unmanaged
    where T4 : unmanaged
{
    private uint _handle;
    private bool[] _alive;

    internal ArchetypeQuery(uint handle)
    {
        _handle = handle;
        _alive = new bool[] { true };
    }

    public ArchetypeQuery<T1, T2, T3, T4> GetEnumerator() => this;

    public Span<T1> Column1 { get; private set; }
    public Span<T2> Column2 { get; private set; }
    public Span<T3> Column3 { get; private set; }
    public Span<T4> Column4 { get; private set; }

    public ArchetypeQuery<T1, T2, T3, T4> Current => this;

    public unsafe bool MoveNext()
    {
        if (!_alive[0]) return false;

        const int N = 4;
        nint* ptrs = stackalloc nint[N];
        uint* sizes = stackalloc uint[N];
        uint count;

        byte hasNext = NativeMethods.acacia_query_next_archetype(
            _handle, (IntPtr)ptrs, (IntPtr)sizes, (IntPtr)(&count));

        if (hasNext == 0) return false;

        ValidateSizes(sizes);

        Column1 = new Span<T1>((void*)ptrs[0], (int)count);
        Column2 = new Span<T2>((void*)ptrs[1], (int)count);
        Column3 = new Span<T3>((void*)ptrs[2], (int)count);
        Column4 = new Span<T4>((void*)ptrs[3], (int)count);
        return true;
    }

    [Conditional("DEBUG")]
    private static unsafe void ValidateSizes(uint* sizes)
    {
        Engine.Debug.Assert((int)sizes[0] == sizeof(T1),
            $"Query column 0 size mismatch: engine has {sizes[0]} bytes, managed expects {sizeof(T1)} bytes for {typeof(T1).Name}");
        Engine.Debug.Assert((int)sizes[1] == sizeof(T2),
            $"Query column 1 size mismatch: engine has {sizes[1]} bytes, managed expects {sizeof(T2)} bytes for {typeof(T2).Name}");
        Engine.Debug.Assert((int)sizes[2] == sizeof(T3),
            $"Query column 2 size mismatch: engine has {sizes[2]} bytes, managed expects {sizeof(T3)} bytes for {typeof(T3).Name}");
        Engine.Debug.Assert((int)sizes[3] == sizeof(T4),
            $"Query column 3 size mismatch: engine has {sizes[3]} bytes, managed expects {sizeof(T4)} bytes for {typeof(T4).Name}");
    }

    public void Dispose()
    {
        if (_alive[0])
        {
            NativeMethods.acacia_query_end(_handle);
            _alive[0] = false;
        }
    }
}
