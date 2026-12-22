using System.Numerics;
using Acacia.Engine.Mathematics;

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
public sealed class SpatialMap3D<T> : IDisposable
    where T : unmanaged
{
    private const float DefaultBoundsHalfExtent = 1024f;
    private const int DefaultMaxLeafElements = 16;
    private const int DefaultMaxDepth = 8;

    private readonly NativeCollectionHandle _handle;

    /// <summary>Create a map with default bounds (-1024..1024 on each axis), max-leaf=16, max-depth=8.</summary>
    public SpatialMap3D()
        : this(
            Aabb3D.FromMinMax(
                new Vector3(-DefaultBoundsHalfExtent, -DefaultBoundsHalfExtent, -DefaultBoundsHalfExtent),
                new Vector3(DefaultBoundsHalfExtent, DefaultBoundsHalfExtent, DefaultBoundsHalfExtent)
            ),
            DefaultMaxLeafElements,
            DefaultMaxDepth
        ) { }

    /// <summary>Create a map with explicit bounds and subdivision configuration.</summary>
    /// <exception cref="InvalidOperationException">
    /// <c>sizeof(T) &gt; 8</c>, or the native allocator returned null.
    /// </exception>
    public SpatialMap3D(Aabb3D bounds, int maxLeafElements = DefaultMaxLeafElements, int maxDepth = DefaultMaxDepth)
    {
        ValueMarshal.EnsureValueSizeFits<T>();
        if (maxLeafElements <= 0)
            throw new ArgumentOutOfRangeException(nameof(maxLeafElements), maxLeafElements, "Must be positive.");
        if (maxDepth < 0)
            throw new ArgumentOutOfRangeException(nameof(maxDepth), maxDepth, "Must be non-negative.");

        ulong raw = NativeMethods.acacia_collections_spatial_map3d_new(
            bounds.AsFfi(),
            (uint)maxLeafElements,
            (uint)maxDepth
        );

        if (raw == 0)
            throw new InvalidOperationException("Failed to allocate native SpatialMap3D.");
        _handle = new NativeCollectionHandle(raw, static h =>
            NativeMethods.acacia_collections_spatial_map3d_dispose(h)
        );
    }

    private SpatialMap3D(ulong handle, bool ownsHandle) =>
        _handle = new NativeCollectionHandle(
            handle,
            ownsHandle ? static h => NativeMethods.acacia_collections_spatial_map3d_dispose(h) : null
        );

    internal static SpatialMap3D<T> WrapBorrowed(ulong handle) => new(handle, ownsHandle: false);

    /// <summary>Insert an element with its bounding box. Returns a stable handle for later mutation.</summary>
    /// <exception cref="InvalidOperationException">The native insert call failed.</exception>
    public SpatialHandle Insert(Aabb3D aabb, T value) => _handle.WithHandle(nameof(SpatialMap3D<T>), raw =>
        {
            unsafe
            {
                FfiSpatialHandle ffi;
                byte ok = NativeMethods.acacia_collections_spatial_map3d_insert(
                    raw,
                    aabb.AsFfi(),
                    ValueMarshal.PackValue(value),
                    (IntPtr)(&ffi)
                );
                if (ok == 0)
                    throw new InvalidOperationException("SpatialMap3D.Insert failed in native code.");
                return new SpatialHandle(ffi.Index, ffi.Generation);
            }
        });

    /// <summary>Remove an element by handle. Returns <c>true</c> if removed; <c>false</c> for stale handles.</summary>
    public bool Remove(SpatialHandle handle) => _handle.WithHandle(nameof(SpatialMap3D<T>), raw =>
        {
            unsafe
            {
                ulong outValue;
                var ffi = new FfiSpatialHandle { Index = handle.Index, Generation = handle.Generation };
                return NativeMethods.acacia_collections_spatial_map3d_remove(raw, ffi, (IntPtr)(&outValue)) != 0;
            }
        });

    /// <summary>Update the AABB of an existing element. No-op for stale handles.</summary>
    public void Update(SpatialHandle handle, Aabb3D newAabb) => _handle.WithHandle(nameof(SpatialMap3D<T>), raw =>
        {
            var ffi = new FfiSpatialHandle { Index = handle.Index, Generation = handle.Generation };
            NativeMethods.acacia_collections_spatial_map3d_update(raw, ffi, newAabb.AsFfi());
        });

    /// <summary>
    /// Find the elements whose AABBs overlap <paramref name="query"/>. Writes as many as fit into
    /// <paramref name="results"/> and returns the total match count, which exceeds
    /// <c>results.Length</c> when some did not fit.
    /// </summary>
    public int QueryAabb(Aabb3D query, Span<T> results)
    {
        FfiAabb3D state = query.AsFfi();
        return NativeQuery.IntoSpan<FfiAabb3D, ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunAabb,
            ValueMarshal.UnpackValue<T>
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every element whose AABB overlaps
    /// <paramref name="query"/>. Returns the match count.
    /// </summary>
    public int QueryAabb(Aabb3D query, List<T> results)
    {
        FfiAabb3D state = query.AsFfi();
        return NativeQuery.IntoList<FfiAabb3D, ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunAabb,
            ValueMarshal.UnpackValue<T>
        );
    }

    /// <summary>
    /// Find the elements whose AABBs overlap the sphere at <paramref name="center"/> with
    /// <paramref name="radius"/>. Writes as many as fit into <paramref name="results"/> and returns
    /// the total match count, which exceeds <c>results.Length</c> when some did not fit.
    /// </summary>
    public int QuerySphere(Vector3 center, float radius, Span<T> results)
    {
        (Vec3 Center, float Radius) state = SphereState(center, radius);
        return NativeQuery.IntoSpan<(Vec3 Center, float Radius), ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunSphere,
            ValueMarshal.UnpackValue<T>
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every element whose AABB overlaps the
    /// sphere at <paramref name="center"/> with <paramref name="radius"/>. Returns the match count.
    /// </summary>
    public int QuerySphere(Vector3 center, float radius, List<T> results)
    {
        (Vec3 Center, float Radius) state = SphereState(center, radius);
        return NativeQuery.IntoList<(Vec3 Center, float Radius), ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunSphere,
            ValueMarshal.UnpackValue<T>
        );
    }

    /// <summary>Rebuild the octree from the current live element set. Invalidates outstanding handles.</summary>
    public void Rebuild() =>
        _handle.WithHandle(nameof(SpatialMap3D<T>), static raw =>
            NativeMethods.acacia_collections_spatial_map3d_rebuild(raw)
        );

    /// <summary>Remove all elements.</summary>
    public void Clear() =>
        _handle.WithHandle(nameof(SpatialMap3D<T>), static raw =>
            NativeMethods.acacia_collections_spatial_map3d_clear(raw)
        );

    /// <summary>Number of elements currently stored.</summary>
    public int Count =>
        _handle.WithHandle(nameof(SpatialMap3D<T>), static raw =>
            NativeMethods.acacia_collections_spatial_map3d_len(raw)
        );

    /// <summary>Release the native handle.</summary>
    public void Dispose() => _handle.Dispose();

    private static int RunAabb(ulong raw, in FfiAabb3D query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_spatial_map3d_query_aabb(raw, query, buffer, capacity);

    private static (Vec3 Center, float Radius) SphereState(Vector3 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        return (center.AsFfi(), RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius)));
    }

    private static int RunSphere(ulong raw, in (Vec3 Center, float Radius) query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_spatial_map3d_query_sphere(raw, query.Center, query.Radius, buffer, capacity);
}
