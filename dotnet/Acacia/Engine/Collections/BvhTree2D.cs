using System.Numerics;
using Acacia.Engine.Mathematics;
using RayQuery = (Acacia.Engine.Vec2 Origin, Acacia.Engine.Vec2 Direction, float MaxDistance);

namespace Acacia.Engine.Collections;

/// <summary>
/// Bounding-volume hierarchy over rectangles for overlap and raycast queries. Build via
/// <see cref="Build"/> or accumulate elements via <see cref="Insert"/>; release with <see cref="Dispose"/>.
/// </summary>
/// <remarks>
/// The native tree indexes the bounds; the values stay in managed memory, so <typeparamref name="T"/>
/// may be any type. Like the .NET collections, a tree is not safe to mutate from one thread while
/// another uses it.
/// </remarks>
/// <typeparam name="T">Element value type.</typeparam>
public sealed class BvhTree2D<T> : IDisposable
{
    private readonly NativeCollectionHandle _handle;
    private readonly ValueTable<T> _values = new();
    private readonly NativeQuery.Convert<FfiRayHit, RayHit<T>> _toHit;

    private BvhTree2D(ulong handle, bool ownsHandle)
    {
        _handle = new NativeCollectionHandle(
            handle,
            ownsHandle ? static h => NativeMethods.acacia_collections_bvh_tree2d_dispose(h) : null
        );
        _toHit = ToHit;
    }

    internal static BvhTree2D<T> WrapBorrowed(ulong handle) => new(handle, ownsHandle: false);

    /// <summary>Create a tree with no elements.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public static BvhTree2D<T> Empty()
    {
        ulong handle = NativeMethods.acacia_collections_bvh_tree2d_build(IntPtr.Zero, IntPtr.Zero, 0);
        if (handle == 0)
            throw new InvalidOperationException("Failed to allocate native BvhTree2D.");
        return new BvhTree2D<T>(handle, ownsHandle: true);
    }

    /// <summary>
    /// Build a BVH from a sequence of <c>(Bounds, Value)</c> pairs. Empty inputs produce an empty tree.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The native allocator returned null, or the native insert failed.
    /// </exception>
    public static BvhTree2D<T> Build(ReadOnlySpan<(Rect Bounds, T Value)> elements)
    {
        BvhTree2D<T> tree = Empty();
        try
        {
            tree.InsertBatch(elements);
            return tree;
        }
        catch
        {
            tree.Dispose();
            throw;
        }
    }

    /// <summary>Insert an element with its rectangle. Triggers a BVH rebuild.</summary>
    /// <exception cref="InvalidOperationException">The native insert call failed.</exception>
    public BvhHandle Insert(Rect rect, T value) => _handle.WithHandle(nameof(BvhTree2D<T>), raw =>
        {
            unsafe
            {
                ulong id = _values.Add(value);
                FfiBvhHandle ffi;
                byte ok = NativeMethods.acacia_collections_bvh_tree2d_insert(raw, rect.AsFfi(), id, (IntPtr)(&ffi));
                if (ok == 0)
                {
                    _values.Take(id);
                    throw new InvalidOperationException("BvhTree2D.Insert failed in native code.");
                }
                return new BvhHandle(ffi.Index, ffi.Generation);
            }
        });

    /// <summary>
    /// Insert every element of <paramref name="elements"/> and rebuild the BVH once, or insert none
    /// of them when the native insert fails. Handles are not returned; use <see cref="Insert"/> for
    /// elements that move or leave.
    /// </summary>
    /// <exception cref="InvalidOperationException">The native insert failed.</exception>
    public void InsertBatch(ReadOnlySpan<(Rect Bounds, T Value)> elements) =>
        _values.InsertBatch<Rect, FfiRect>(
            _handle,
            nameof(BvhTree2D<T>),
            elements,
            static bounds => bounds.AsFfi(),
            static (raw, rects, ids, count) =>
                NativeMethods.acacia_collections_bvh_tree2d_insert_batch(raw, rects, ids, count)
        );

    /// <summary>Remove an element by handle. Triggers a BVH rebuild. Returns <c>false</c> for stale handles.</summary>
    public bool Remove(BvhHandle handle) => _handle.WithHandle(nameof(BvhTree2D<T>), raw =>
        {
            unsafe
            {
                ulong id;
                var ffi = new FfiBvhHandle { Index = handle.Index, Generation = handle.Generation };
                if (NativeMethods.acacia_collections_bvh_tree2d_remove(raw, ffi, (IntPtr)(&id)) == 0)
                    return false;
                _values.Take(id);
                return true;
            }
        });

    /// <summary>
    /// Move an element to <paramref name="newRect"/>. Returns whether it moved: <c>false</c> for a stale handle or an
    /// inverted or non-finite rectangle, which change nothing.
    /// </summary>
    public bool Update(BvhHandle handle, Rect newRect) => _handle.WithHandle(nameof(BvhTree2D<T>), raw =>
        {
            var ffi = new FfiBvhHandle { Index = handle.Index, Generation = handle.Generation };
            return NativeMethods.acacia_collections_bvh_tree2d_update(raw, ffi, newRect.AsFfi()) != 0;
        });

    /// <summary>
    /// Find the elements whose rectangles overlap <paramref name="query"/>. Writes as many as fit
    /// into <paramref name="results"/> and returns the total match count, which exceeds
    /// <c>results.Length</c> when some did not fit.
    /// </summary>
    public int QueryRect(Rect query, Span<T> results)
    {
        FfiRect state = query.AsFfi();
        return NativeQuery.IntoSpan<FfiRect, ulong, T>(
            _handle,
            nameof(BvhTree2D<T>),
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
            nameof(BvhTree2D<T>),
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
            nameof(BvhTree2D<T>),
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
            nameof(BvhTree2D<T>),
            in state,
            results,
            RunCircle,
            _values.Lookup
        );
    }

    /// <summary>
    /// Cast a ray through the tree and find every element it hits. Writes as many hits as fit into
    /// <paramref name="results"/>, by ascending entry distance, and returns the total hit count,
    /// which exceeds <c>results.Length</c> when some did not fit.
    /// </summary>
    public int RaycastAll(Vector2 origin, Vector2 direction, float maxDistance, Span<RayHit<T>> results)
    {
        RayQuery state = QueryInput.Ray(origin, direction, maxDistance);
        return NativeQuery.IntoSpan<RayQuery, FfiRayHit, RayHit<T>>(
            _handle,
            nameof(BvhTree2D<T>),
            in state,
            results,
            RunRaycast,
            _toHit
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every hit of the ray, by ascending entry
    /// distance. Returns the hit count.
    /// </summary>
    public int RaycastAll(Vector2 origin, Vector2 direction, float maxDistance, List<RayHit<T>> results)
    {
        RayQuery state = QueryInput.Ray(origin, direction, maxDistance);
        return NativeQuery.IntoList<RayQuery, FfiRayHit, RayHit<T>>(
            _handle,
            nameof(BvhTree2D<T>),
            in state,
            results,
            RunRaycast,
            _toHit
        );
    }

    /// <summary>
    /// Find the elements whose rectangles contain <paramref name="point"/>, edges included. Writes as
    /// many as fit into <paramref name="results"/> and returns the total match count, which exceeds
    /// <c>results.Length</c> when some did not fit.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    public int QueryPoint(Vector2 point, Span<T> results)
    {
        Vec2 state = QueryInput.Point(point);
        return NativeQuery.IntoSpan<Vec2, ulong, T>(
            _handle,
            nameof(BvhTree2D<T>),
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
            nameof(BvhTree2D<T>),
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
        (bool found, RayHit<T> first) = _handle.WithHandle(nameof(BvhTree2D<T>), raw =>
        {
            unsafe
            {
                FfiRayHit ffi;
                byte ok = NativeMethods.acacia_collections_bvh_tree2d_raycast(
                    raw,
                    ray.Origin,
                    ray.Direction,
                    ray.MaxDistance,
                    (IntPtr)(&ffi)
                );
                return ok == 0 ? (false, default) : (true, ToHit(ffi));
            }
        });
        hit = first;
        return found;
    }

    /// <summary>
    /// Find the element nearest <paramref name="point"/>: the one whose rectangle comes closest,
    /// with the closest point of that rectangle and its squared distance, 0 when the rectangle
    /// contains the point. Returns <c>null</c> when the tree is empty.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="point"/> is not finite.</exception>
    public NearestResult2D<T>? Nearest(Vector2 point)
    {
        Vec2 state = QueryInput.Point(point);
        return _handle.WithHandle(nameof(BvhTree2D<T>), raw =>
        {
            unsafe
            {
                FfiNearestResult2D ffi;
                byte ok = NativeMethods.acacia_collections_bvh_tree2d_nearest(raw, state, (IntPtr)(&ffi));
                return ok == 0
                    ? (NearestResult2D<T>?)null
                    : new NearestResult2D<T>(_values.Get(ffi.Value), ffi.Position.FromFfi(), ffi.DistanceSq);
            }
        });
    }

    /// <summary>Rebuild the BVH from the current live element set.</summary>
    public void Rebuild() =>
        _handle.WithHandle(nameof(BvhTree2D<T>), static raw =>
            NativeMethods.acacia_collections_bvh_tree2d_rebuild(raw)
        );

    /// <summary>Remove all elements. Every handle from before is stale.</summary>
    public void Clear()
    {
        _handle.WithHandle(nameof(BvhTree2D<T>), static raw => NativeMethods.acacia_collections_bvh_tree2d_clear(raw));
        _values.Clear();
    }

    /// <summary>Number of elements currently stored.</summary>
    public int Count =>
        _handle.WithHandle(nameof(BvhTree2D<T>), static raw => NativeMethods.acacia_collections_bvh_tree2d_len(raw));

    /// <summary>Whether the tree holds no elements.</summary>
    public bool IsEmpty => Count == 0;

    /// <summary>Release the native handle and the values the tree held.</summary>
    public void Dispose()
    {
        _handle.Dispose();
        _values.Clear();
    }

    private static int RunPoint(ulong raw, in Vec2 point, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_bvh_tree2d_query_point(raw, point, buffer, capacity);

    private static int RunCircle(ulong raw, in (Vec2 Center, float Radius) query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_bvh_tree2d_query_circle(raw, query.Center, query.Radius, buffer, capacity);

    private static int RunRect(ulong raw, in FfiRect query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_bvh_tree2d_query_rect(raw, query, buffer, capacity);

    private static int RunRaycast(ulong raw, in RayQuery ray, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_bvh_tree2d_raycast_all(
            raw,
            ray.Origin,
            ray.Direction,
            ray.MaxDistance,
            buffer,
            capacity
        );

    private RayHit<T> ToHit(FfiRayHit hit) => new(_values.Get(hit.Value), hit.Distance);
}
