using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Collections;

/// <summary>
/// Quadtree-backed spatial map. Insert entities with rectangles and query for elements overlapping
/// an area. Backed by a native handle from <c>acacia-collections</c>; release with <see cref="Dispose"/>.
/// </summary>
/// <remarks>
/// The native map indexes the bounds; the values stay in managed memory, so <typeparamref name="T"/>
/// may be any type. Like the .NET collections, a map is not safe to mutate from one thread while
/// another uses it.
/// </remarks>
/// <typeparam name="T">Element value type.</typeparam>
public sealed class SpatialMap2D<T> : IDisposable
{
    private readonly NativeCollectionHandle _handle;
    private readonly ValueTable<T> _values = new();

    /// <summary>Create a map with the default <see cref="SpatialMapConfig2D"/>.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public SpatialMap2D()
        : this(default) { }

    /// <summary>Create a map whose quadtree subdivides as <paramref name="config"/> says.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public SpatialMap2D(SpatialMapConfig2D config)
    {
        ulong raw = NativeMethods.acacia_collections_spatial_map2d_new(
            config.Bounds.AsFfi(),
            (uint)config.MaxLeafElements,
            (uint)config.MaxDepth
        );
        if (raw == 0)
            throw new InvalidOperationException("Failed to allocate native SpatialMap2D.");
        _handle = new NativeCollectionHandle(raw, static h =>
            NativeMethods.acacia_collections_spatial_map2d_dispose(h)
        );
    }

    private SpatialMap2D(ulong handle, bool ownsHandle) =>
        _handle = new NativeCollectionHandle(
            handle,
            ownsHandle ? static h => NativeMethods.acacia_collections_spatial_map2d_dispose(h) : null
        );

    internal static SpatialMap2D<T> WrapBorrowed(ulong handle) => new(handle, ownsHandle: false);

    /// <summary>
    /// Create a map whose quadtree subdivides as <paramref name="config"/> says, holding
    /// <paramref name="elements"/>.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The native allocator returned null, or the native insert failed.
    /// </exception>
    public static SpatialMap2D<T> Build(SpatialMapConfig2D config, ReadOnlySpan<(Rect Bounds, T Value)> elements)
    {
        var map = new SpatialMap2D<T>(config);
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

    /// <summary>Insert an element with its rectangle. Returns a stable handle for later mutation.</summary>
    /// <exception cref="InvalidOperationException">The native insert call failed.</exception>
    public SpatialHandle Insert(Rect rect, T value) => _handle.WithHandle(nameof(SpatialMap2D<T>), raw =>
        {
            unsafe
            {
                ulong id = _values.Add(value);
                FfiSpatialHandle ffi;
                byte ok = NativeMethods.acacia_collections_spatial_map2d_insert(raw, rect.AsFfi(), id, (IntPtr)(&ffi));
                if (ok == 0)
                {
                    _values.Take(id);
                    throw new InvalidOperationException("SpatialMap2D.Insert failed in native code.");
                }
                return new SpatialHandle(ffi.Index, ffi.Generation);
            }
        });

    /// <summary>
    /// Insert every element of <paramref name="elements"/>, or none of them when the native insert
    /// fails. Handles are not returned; use <see cref="Insert"/> for elements that move or leave.
    /// </summary>
    /// <exception cref="InvalidOperationException">The native insert failed.</exception>
    public void InsertBatch(ReadOnlySpan<(Rect Bounds, T Value)> elements) =>
        _values.InsertBatch<Rect, FfiRect>(
            _handle,
            nameof(SpatialMap2D<T>),
            elements,
            static bounds => bounds.AsFfi(),
            static (raw, rects, ids, count) =>
                NativeMethods.acacia_collections_spatial_map2d_insert_batch(raw, rects, ids, count)
        );

    /// <summary>Remove an element by handle. Returns <c>true</c> if removed; <c>false</c> for stale handles.</summary>
    public bool Remove(SpatialHandle handle) => _handle.WithHandle(nameof(SpatialMap2D<T>), raw =>
        {
            unsafe
            {
                ulong id;
                var ffi = new FfiSpatialHandle { Index = handle.Index, Generation = handle.Generation };
                if (NativeMethods.acacia_collections_spatial_map2d_remove(raw, ffi, (IntPtr)(&id)) == 0)
                    return false;
                _values.Take(id);
                return true;
            }
        });

    /// <summary>
    /// Move an element to <paramref name="newRect"/>. Returns whether it moved: <c>false</c> for a stale handle or an
    /// inverted or non-finite rectangle, which change nothing.
    /// </summary>
    public bool Update(SpatialHandle handle, Rect newRect) => _handle.WithHandle(nameof(SpatialMap2D<T>), raw =>
        {
            var ffi = new FfiSpatialHandle { Index = handle.Index, Generation = handle.Generation };
            return NativeMethods.acacia_collections_spatial_map2d_update(raw, ffi, newRect.AsFfi()) != 0;
        });

    /// <summary>
    /// Find the elements whose rectangles overlap <paramref name="query"/>. Writes as many as fit into
    /// <paramref name="results"/> and returns the total match count, which exceeds
    /// <c>results.Length</c> when some did not fit.
    /// </summary>
    public int QueryRect(Rect query, Span<T> results)
    {
        FfiRect state = query.AsFfi();
        return NativeQuery.IntoSpan<FfiRect, ulong, T>(
            _handle,
            nameof(SpatialMap2D<T>),
            in state,
            results,
            RunRect,
            _values.Lookup
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every element whose rectangle overlaps
    /// <paramref name="query"/>. Returns the match count.
    /// </summary>
    public int QueryRect(Rect query, List<T> results)
    {
        FfiRect state = query.AsFfi();
        return NativeQuery.IntoList<FfiRect, ulong, T>(
            _handle,
            nameof(SpatialMap2D<T>),
            in state,
            results,
            RunRect,
            _values.Lookup
        );
    }

    /// <summary>
    /// Find the elements whose rectangles overlap the circle at <paramref name="center"/> with
    /// <paramref name="radius"/>. Writes as many as fit into <paramref name="results"/> and returns
    /// the total match count, which exceeds <c>results.Length</c> when some did not fit.
    /// </summary>
    public int QueryCircle(Vector2 center, float radius, Span<T> results)
    {
        (Vec2 Center, float Radius) state = QueryInput.Circle(center, radius);
        return NativeQuery.IntoSpan<(Vec2 Center, float Radius), ulong, T>(
            _handle,
            nameof(SpatialMap2D<T>),
            in state,
            results,
            RunCircle,
            _values.Lookup
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every element whose rectangle overlaps the
    /// circle at <paramref name="center"/> with <paramref name="radius"/>. Returns the match count.
    /// </summary>
    public int QueryCircle(Vector2 center, float radius, List<T> results)
    {
        (Vec2 Center, float Radius) state = QueryInput.Circle(center, radius);
        return NativeQuery.IntoList<(Vec2 Center, float Radius), ulong, T>(
            _handle,
            nameof(SpatialMap2D<T>),
            in state,
            results,
            RunCircle,
            _values.Lookup
        );
    }

    /// <summary>
    /// Find the elements whose rectangles contain <paramref name="point"/>, edges included. Writes as many
    /// as fit into <paramref name="results"/> and returns the total match count, which exceeds
    /// <c>results.Length</c> when some did not fit.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    public int QueryPoint(Vector2 point, Span<T> results)
    {
        Vec2 state = QueryInput.Point(point);
        return NativeQuery.IntoSpan<Vec2, ulong, T>(
            _handle,
            nameof(SpatialMap2D<T>),
            in state,
            results,
            RunPoint,
            _values.Lookup
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every element whose rectangle contains
    /// <paramref name="point"/>, edges included. Returns the match count.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    public int QueryPoint(Vector2 point, List<T> results)
    {
        Vec2 state = QueryInput.Point(point);
        return NativeQuery.IntoList<Vec2, ulong, T>(
            _handle,
            nameof(SpatialMap2D<T>),
            in state,
            results,
            RunPoint,
            _values.Lookup
        );
    }

    /// <summary>
    /// Cast a ray and find the first element it hits: the one whose rectangle it enters soonest,
    /// within <paramref name="maxDistance"/>, at distance
    /// 0 when it starts inside. Returns <c>false</c> when it hits nothing.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="origin"/> is not finite, <paramref name="direction"/> is zero or not finite, or
    /// <paramref name="maxDistance"/> is not finite and positive.
    /// </exception>
    public bool Raycast(Vector2 origin, Vector2 direction, float maxDistance, out RayHit<T> hit)
    {
        (Vec2 Origin, Vec2 Direction, float MaxDistance) ray = QueryInput.Ray(origin, direction, maxDistance);
        (bool found, RayHit<T> first) = _handle.WithHandle(nameof(SpatialMap2D<T>), raw =>
        {
            unsafe
            {
                FfiRayHit ffi;
                byte ok = NativeMethods.acacia_collections_spatial_map2d_raycast(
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
    /// Find the element nearest <paramref name="point"/>: the one whose rectangle comes closest, with
    /// the closest point of that rectangle and its squared distance, 0 when the rectangle contains the
    /// point. Returns <c>null</c> when the map is empty.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    public NearestResult2D<T>? Nearest(Vector2 point)
    {
        Vec2 state = QueryInput.Point(point);
        return _handle.WithHandle(nameof(SpatialMap2D<T>), raw =>
        {
            unsafe
            {
                FfiNearestResult2D ffi;
                byte ok = NativeMethods.acacia_collections_spatial_map2d_nearest(raw, state, (IntPtr)(&ffi));
                return ok == 0
                    ? (NearestResult2D<T>?)null
                    : new NearestResult2D<T>(_values.Get(ffi.Value), ffi.Position.FromFfi(), ffi.DistanceSq);
            }
        });
    }

    /// <summary>Rebuild the quadtree from the current live element set. Every handle stays good.</summary>
    public void Rebuild() =>
        _handle.WithHandle(nameof(SpatialMap2D<T>), static raw =>
            NativeMethods.acacia_collections_spatial_map2d_rebuild(raw)
        );

    /// <summary>Remove all elements. Every handle from before is stale.</summary>
    public void Clear()
    {
        _handle.WithHandle(nameof(SpatialMap2D<T>), static raw =>
            NativeMethods.acacia_collections_spatial_map2d_clear(raw)
        );
        _values.Clear();
    }

    /// <summary>Number of elements currently stored.</summary>
    public int Count =>
        _handle.WithHandle(nameof(SpatialMap2D<T>), static raw =>
            NativeMethods.acacia_collections_spatial_map2d_len(raw)
        );

    /// <summary>Whether the map holds no elements.</summary>
    public bool IsEmpty => Count == 0;

    /// <summary>Release the native handle and the values the map held.</summary>
    public void Dispose()
    {
        _handle.Dispose();
        _values.Clear();
    }

    private static int RunRect(ulong raw, in FfiRect query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_spatial_map2d_query_rect(raw, query, buffer, capacity);

    private static int RunPoint(ulong raw, in Vec2 point, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_spatial_map2d_query_point(raw, point, buffer, capacity);

    private static int RunCircle(ulong raw, in (Vec2 Center, float Radius) query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_spatial_map2d_query_circle(raw, query.Center, query.Radius, buffer, capacity);
}
