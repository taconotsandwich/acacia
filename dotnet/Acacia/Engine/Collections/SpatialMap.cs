using System.Numerics;
using System.Runtime.CompilerServices;

using Acacia.Engine;

namespace Acacia.Engine.Collections;

/// <summary>
/// Octree-backed spatial map. Insert entities with AABBs and query for elements overlapping
/// a volume. Backed by a native handle from <c>acacia-collections</c>; release with <see cref="Dispose"/>.
/// </summary>
/// <typeparam name="T">
/// Element value type. Must be <c>unmanaged</c> and at most 8 bytes (it is packed into a <c>ulong</c>
/// before crossing the FFI boundary). Common choices: <see cref="long"/>, <see cref="ulong"/>,
/// <see cref="int"/>, an entity-id wrapper struct.
/// </typeparam>
public sealed class SpatialMap<T> : IDisposable where T : unmanaged
{
    private const float DefaultBoundsHalfExtent = 1024f;
    private const int DefaultMaxLeafElements = 16;
    private const int DefaultMaxDepth = 8;

    private IntPtr _handle;
    private readonly bool _ownsHandle = true;

    /// <summary>Create a map with default bounds (-1024..1024 on each axis), max-leaf=16, max-depth=8.</summary>
    public SpatialMap()
        : this(
            Aabb3D.FromMinMax(
                new Vector3(-DefaultBoundsHalfExtent, -DefaultBoundsHalfExtent, -DefaultBoundsHalfExtent),
                new Vector3(DefaultBoundsHalfExtent, DefaultBoundsHalfExtent, DefaultBoundsHalfExtent)),
            DefaultMaxLeafElements,
            DefaultMaxDepth)
    {
    }

    /// <summary>Create a map with explicit bounds and subdivision configuration.</summary>
    /// <exception cref="InvalidOperationException"><c>sizeof(T) &gt; 8</c>, or the native allocator returned null.</exception>
    public SpatialMap(Aabb3D bounds, int maxLeafElements = DefaultMaxLeafElements, int maxDepth = DefaultMaxDepth)
    {
        ValueMarshal.EnsureValueSizeFits<T>();
        if (maxLeafElements <= 0)
            throw new ArgumentOutOfRangeException(nameof(maxLeafElements), maxLeafElements, "Must be positive.");
        if (maxDepth < 0)
            throw new ArgumentOutOfRangeException(nameof(maxDepth), maxDepth, "Must be non-negative.");

        _handle = NativeMethods.acacia_collections_spatial_map_new(
            bounds.AsFfi(),
            (uint)maxLeafElements,
            (uint)maxDepth);

        if (_handle == IntPtr.Zero)
            throw new InvalidOperationException("Failed to allocate native SpatialMap.");
    }

    private SpatialMap(IntPtr handle, bool ownsHandle)
    {
        if (handle == IntPtr.Zero)
            throw new ArgumentException("Handle must not be zero.", nameof(handle));
        _handle = handle;
        _ownsHandle = ownsHandle;
    }

    internal static SpatialMap<T> WrapBorrowed(IntPtr handle) => new(handle, ownsHandle: false);

    /// <summary>Insert an element with its bounding box. Returns a stable handle for later mutation.</summary>
    /// <exception cref="InvalidOperationException">The native insert call failed.</exception>
    public SpatialHandle Insert(Aabb3D aabb, T value)
    {
        ThrowIfDisposed();
        unsafe
        {
            FfiSpatialHandle ffi;
            byte ok = NativeMethods.acacia_collections_spatial_map_insert(
                _handle,
                aabb.AsFfi(),
                ValueMarshal.PackValue(value),
                (IntPtr)(&ffi));
            if (ok == 0)
                throw new InvalidOperationException("SpatialMap.Insert failed in native code.");
            return new SpatialHandle(ffi.Index, ffi.Generation);
        }
    }

    /// <summary>Remove an element by handle. Returns <c>true</c> if removed; <c>false</c> for stale handles.</summary>
    public bool Remove(SpatialHandle handle)
    {
        ThrowIfDisposed();
        unsafe
        {
            ulong outValue;
            var ffi = new FfiSpatialHandle { Index = handle.Index, Generation = handle.Generation };
            return NativeMethods.acacia_collections_spatial_map_remove(_handle, ffi, (IntPtr)(&outValue)) != 0;
        }
    }

    /// <summary>Update the AABB of an existing element. No-op for stale handles.</summary>
    public void Update(SpatialHandle handle, Aabb3D newAabb)
    {
        ThrowIfDisposed();
        var ffi = new FfiSpatialHandle { Index = handle.Index, Generation = handle.Generation };
        NativeMethods.acacia_collections_spatial_map_update(_handle, ffi, newAabb.AsFfi());
    }

    /// <summary>
    /// Find elements whose AABBs overlap <paramref name="query"/>. Writes up to
    /// <c>results.Length</c> values into <paramref name="results"/> and returns the number written.
    /// Results are truncated (not all matches reported) when the buffer is smaller than the match set.
    /// </summary>
    public int QueryAabb(Aabb3D query, Span<T> results)
    {
        ThrowIfDisposed();
        if (results.IsEmpty) return 0;

        unsafe
        {
            FfiAabb3D ffiQuery = query.AsFfi();
            int len = results.Length;
            Span<ulong> scratch = len <= 64 ? stackalloc ulong[len] : new ulong[len];
            fixed (ulong* p = scratch)
            {
                int written = NativeMethods.acacia_collections_spatial_map_query_aabb(
                    _handle, ffiQuery, (IntPtr)p, len);
                ValueMarshal.UnpackInto(scratch[..written], results[..written]);
                return written;
            }
        }
    }

    /// <summary>
    /// Find elements whose AABBs overlap the sphere defined by <paramref name="center"/>
    /// and <paramref name="radius"/>. Returns the number written into <paramref name="results"/>.
    /// </summary>
    public int QuerySphere(Vector3 center, float radius, Span<T> results)
    {
        ThrowIfDisposed();
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        radius = RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
        if (results.IsEmpty) return 0;

        unsafe
        {
            Vec3 ffiCenter = new() { X = center.X, Y = center.Y, Z = center.Z };
            int len = results.Length;
            Span<ulong> scratch = len <= 64 ? stackalloc ulong[len] : new ulong[len];
            fixed (ulong* p = scratch)
            {
                int written = NativeMethods.acacia_collections_spatial_map_query_sphere(
                    _handle, ffiCenter, radius, (IntPtr)p, len);
                ValueMarshal.UnpackInto(scratch[..written], results[..written]);
                return written;
            }
        }
    }

    /// <summary>Rebuild the octree from the current live element set. Invalidates outstanding handles.</summary>
    public void Rebuild()
    {
        ThrowIfDisposed();
        NativeMethods.acacia_collections_spatial_map_rebuild(_handle);
    }

    /// <summary>Remove all elements.</summary>
    public void Clear()
    {
        ThrowIfDisposed();
        NativeMethods.acacia_collections_spatial_map_clear(_handle);
    }

    /// <summary>Number of elements currently stored.</summary>
    public int Count
    {
        get
        {
            ThrowIfDisposed();
            return NativeMethods.acacia_collections_spatial_map_len(_handle);
        }
    }

    /// <summary>Release the native handle.</summary>
    public void Dispose()
    {
        if (_handle != IntPtr.Zero)
        {
            if (_ownsHandle)
                NativeMethods.acacia_collections_spatial_map_dispose(_handle);
            _handle = IntPtr.Zero;
        }
        GC.SuppressFinalize(this);
    }

    ~SpatialMap()
    {
        if (_handle != IntPtr.Zero)
        {
            if (_ownsHandle)
                NativeMethods.acacia_collections_spatial_map_dispose(_handle);
            _handle = IntPtr.Zero;
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void ThrowIfDisposed()
    {
        if (_handle == IntPtr.Zero)
            throw new ObjectDisposedException(nameof(SpatialMap<T>));
    }
}
