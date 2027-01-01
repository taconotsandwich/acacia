using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Collections;

/// <summary>
/// Octree-backed spatial map. Insert entities with AABBs and query for elements overlapping
/// a volume. Backed by a native handle from <c>acacia-collections</c>; release with <see cref="Dispose"/>.
/// </summary>
/// <remarks>
/// The native map indexes the bounds; the values stay in managed memory, so <typeparamref name="T"/>
/// may be any type. Like the .NET collections, a map is not safe to mutate from one thread while
/// another uses it.
/// </remarks>
/// <typeparam name="T">Element value type.</typeparam>
public sealed class SpatialMap3D<T> : IDisposable
{
    private readonly NativeCollectionHandle _handle;
    private readonly ValueTable<T> _values = new();

    /// <summary>Create a map with the default <see cref="SpatialMapConfig3D"/>.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public SpatialMap3D()
        : this(default) { }

    /// <summary>Create a map whose octree subdivides as <paramref name="config"/> says.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public SpatialMap3D(SpatialMapConfig3D config)
    {
        ulong raw = NativeMethods.acacia_collections_spatial_map3d_new(
            config.Bounds.AsFfi(),
            (uint)config.MaxLeafElements,
            (uint)config.MaxDepth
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

    /// <summary>
    /// Create a map whose octree subdivides as <paramref name="config"/> says, holding
    /// <paramref name="elements"/>.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The native allocator returned null, or the native insert failed.
    /// </exception>
    public static SpatialMap3D<T> Build(SpatialMapConfig3D config, ReadOnlySpan<(Aabb3D Bounds, T Value)> elements)
    {
        var map = new SpatialMap3D<T>(config);
        try
        {
            map.InsertBatch(elements);
            return map;
        }
        catch
        {
            map.Dispose();
            throw;
        }
    }

    /// <summary>Insert an element with its bounding box. Returns a stable handle for later mutation.</summary>
    /// <exception cref="InvalidOperationException">The native insert call failed.</exception>
    public SpatialHandle Insert(Aabb3D aabb, T value) => _handle.WithHandle(nameof(SpatialMap3D<T>), raw =>
        {
            unsafe
            {
                ulong id = _values.Add(value);
                FfiSpatialHandle ffi;
                byte ok = NativeMethods.acacia_collections_spatial_map3d_insert(raw, aabb.AsFfi(), id, (IntPtr)(&ffi));
                if (ok == 0)
                {
                    _values.Take(id);
                    throw new InvalidOperationException("SpatialMap3D.Insert failed in native code.");
                }
                return new SpatialHandle(ffi.Index, ffi.Generation);
            }
        });

    /// <summary>
    /// Insert every element of <paramref name="elements"/>, or none of them when the native insert
    /// fails. Handles are not returned; use <see cref="Insert"/> for elements that move or leave.
    /// </summary>
    /// <exception cref="InvalidOperationException">The native insert failed.</exception>
    public void InsertBatch(ReadOnlySpan<(Aabb3D Bounds, T Value)> elements) =>
        _values.InsertBatch<Aabb3D, FfiAabb3D>(
            _handle,
            nameof(SpatialMap3D<T>),
            elements,
            static bounds => bounds.AsFfi(),
            static (raw, aabbs, ids, count) =>
                NativeMethods.acacia_collections_spatial_map3d_insert_batch(raw, aabbs, ids, count)
        );

    /// <summary>Remove an element by handle. Returns <c>true</c> if removed; <c>false</c> for stale handles.</summary>
    public bool Remove(SpatialHandle handle) => _handle.WithHandle(nameof(SpatialMap3D<T>), raw =>
        {
            unsafe
            {
                ulong id;
                var ffi = new FfiSpatialHandle { Index = handle.Index, Generation = handle.Generation };
                if (NativeMethods.acacia_collections_spatial_map3d_remove(raw, ffi, (IntPtr)(&id)) == 0)
                    return false;
                _values.Take(id);
                return true;
            }
        });

    /// <summary>
    /// Move an element to <paramref name="newAabb"/>. Returns whether it moved: <c>false</c> for a stale handle or an
    /// inverted or non-finite box, which change nothing.
    /// </summary>
    public bool Update(SpatialHandle handle, Aabb3D newAabb) => _handle.WithHandle(nameof(SpatialMap3D<T>), raw =>
        {
            var ffi = new FfiSpatialHandle { Index = handle.Index, Generation = handle.Generation };
            return NativeMethods.acacia_collections_spatial_map3d_update(raw, ffi, newAabb.AsFfi()) != 0;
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
            _values.Lookup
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
            _values.Lookup
        );
    }

    /// <summary>
    /// Find the elements whose AABBs overlap the sphere at <paramref name="center"/> with
    /// <paramref name="radius"/>. Writes as many as fit into <paramref name="results"/> and returns
    /// the total match count, which exceeds <c>results.Length</c> when some did not fit.
    /// </summary>
    public int QuerySphere(Vector3 center, float radius, Span<T> results)
    {
        (Vec3 Center, float Radius) state = QueryInput.Sphere(center, radius);
        return NativeQuery.IntoSpan<(Vec3 Center, float Radius), ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunSphere,
            _values.Lookup
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every element whose AABB overlaps the
    /// sphere at <paramref name="center"/> with <paramref name="radius"/>. Returns the match count.
    /// </summary>
    public int QuerySphere(Vector3 center, float radius, List<T> results)
    {
        (Vec3 Center, float Radius) state = QueryInput.Sphere(center, radius);
        return NativeQuery.IntoList<(Vec3 Center, float Radius), ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunSphere,
            _values.Lookup
        );
    }

    /// <summary>
    /// Find the elements whose AABBs intersect <paramref name="frustum"/>. Writes as many as fit
    /// into <paramref name="results"/> and returns the total match count, which exceeds
    /// <c>results.Length</c> when some did not fit.
    /// </summary>
    public int QueryFrustum(Frustum frustum, Span<T> results)
    {
        FfiFrustum state = FrustumState(frustum);
        return NativeQuery.IntoSpan<FfiFrustum, ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunFrustum,
            _values.Lookup
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every element whose AABB intersects
    /// <paramref name="frustum"/>. Returns the match count.
    /// </summary>
    public int QueryFrustum(Frustum frustum, List<T> results)
    {
        FfiFrustum state = FrustumState(frustum);
        return NativeQuery.IntoList<FfiFrustum, ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunFrustum,
            _values.Lookup
        );
    }

    /// <summary>
    /// Find the elements whose AABBs contain <paramref name="point"/>, faces included. Writes as many
    /// as fit into <paramref name="results"/> and returns the total match count, which exceeds
    /// <c>results.Length</c> when some did not fit.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    public int QueryPoint(Vector3 point, Span<T> results)
    {
        Vec3 state = QueryInput.Point(point);
        return NativeQuery.IntoSpan<Vec3, ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunPoint,
            _values.Lookup
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every element whose AABB contains
    /// <paramref name="point"/>, faces included. Returns the match count.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    public int QueryPoint(Vector3 point, List<T> results)
    {
        Vec3 state = QueryInput.Point(point);
        return NativeQuery.IntoList<Vec3, ulong, T>(
            _handle,
            nameof(SpatialMap3D<T>),
            in state,
            results,
            RunPoint,
            _values.Lookup
        );
    }

    /// <summary>
    /// Cast a ray and find the first element it hits: the one whose AABB it enters soonest,
    /// within <paramref name="maxDistance"/>, at distance
    /// 0 when it starts inside. Returns <c>false</c> when it hits nothing.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="origin"/> is not finite, <paramref name="direction"/> is zero or not finite, or
    /// <paramref name="maxDistance"/> is not finite and positive.
    /// </exception>
    public bool Raycast(Vector3 origin, Vector3 direction, float maxDistance, out RayHit<T> hit)
    {
        (Vec3 Origin, Vec3 Direction, float MaxDistance) ray = QueryInput.Ray(origin, direction, maxDistance);
        (bool found, RayHit<T> first) = _handle.WithHandle(nameof(SpatialMap3D<T>), raw =>
        {
            unsafe
            {
                FfiRayHit ffi;
                byte ok = NativeMethods.acacia_collections_spatial_map3d_raycast(
                    raw,
                    ray.Origin,
                    ray.Direction,
                    ray.MaxDistance,
                    (IntPtr)(&ffi)
                );
                return ok == 0 ? (false, default) : (true, new RayHit<T>(_values.Get(ffi.Value), ffi.Distance));
            }
        });
        hit = first;
        return found;
    }

    /// <summary>
    /// Find the element nearest <paramref name="point"/>: the one whose AABB comes closest, with
    /// the closest point of that AABB and its squared distance, 0 when the AABB contains the
    /// point. Returns <c>null</c> when the map is empty.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    public NearestResult3D<T>? Nearest(Vector3 point)
    {
        Vec3 state = QueryInput.Point(point);
        return _handle.WithHandle(nameof(SpatialMap3D<T>), raw =>
        {
            unsafe
            {
                FfiNearestResult3D ffi;
                byte ok = NativeMethods.acacia_collections_spatial_map3d_nearest(raw, state, (IntPtr)(&ffi));
                return ok == 0
                    ? (NearestResult3D<T>?)null
                    : new NearestResult3D<T>(_values.Get(ffi.Value), ffi.Position.FromFfi(), ffi.DistanceSq);
            }
        });
    }

    /// <summary>Rebuild the octree from the current live element set. Every handle stays good.</summary>
    public void Rebuild() =>
        _handle.WithHandle(nameof(SpatialMap3D<T>), static raw =>
            NativeMethods.acacia_collections_spatial_map3d_rebuild(raw)
        );

    /// <summary>Remove all elements. Every handle from before is stale.</summary>
    public void Clear()
    {
        _handle.WithHandle(nameof(SpatialMap3D<T>), static raw =>
            NativeMethods.acacia_collections_spatial_map3d_clear(raw)
        );
        _values.Clear();
    }

    /// <summary>Number of elements currently stored.</summary>
    public int Count =>
        _handle.WithHandle(nameof(SpatialMap3D<T>), static raw =>
            NativeMethods.acacia_collections_spatial_map3d_len(raw)
        );

    /// <summary>Whether the map holds no elements.</summary>
    public bool IsEmpty => Count == 0;

    /// <summary>Release the native handle and the values the map held.</summary>
    public void Dispose()
    {
        _handle.Dispose();
        _values.Clear();
    }

    private static int RunAabb(ulong raw, in FfiAabb3D query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_spatial_map3d_query_aabb(raw, query, buffer, capacity);

    private static int RunPoint(ulong raw, in Vec3 point, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_spatial_map3d_query_point(raw, point, buffer, capacity);

    private static FfiFrustum FrustumState(Frustum frustum)
    {
        ReadOnlySpan<Plane> planes =
        [
            frustum.Left,
            frustum.Right,
            frustum.Bottom,
            frustum.Top,
            frustum.Near,
            frustum.Far,
        ];
        foreach (Plane plane in planes)
        {
            RuntimeReferenceGuards.RequireFinite(plane.Normal, nameof(frustum));
            RuntimeReferenceGuards.RequireFinite(plane.D, nameof(frustum));
        }
        return frustum.AsFfi();
    }

    private static int RunFrustum(ulong raw, in FfiFrustum frustum, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_spatial_map3d_query_frustum(raw, frustum, buffer, capacity);

    private static int RunSphere(ulong raw, in (Vec3 Center, float Radius) query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_spatial_map3d_query_sphere(raw, query.Center, query.Radius, buffer, capacity);
}
