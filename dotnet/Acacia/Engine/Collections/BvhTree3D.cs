using System.Numerics;
using Acacia.Engine.Mathematics;
using RayQuery = (Acacia.Engine.Vec3 Origin, Acacia.Engine.Vec3 Direction, float MaxDistance);

namespace Acacia.Engine.Collections;

/// <summary>
/// Bounding-volume hierarchy for overlap and raycast queries. Build via <see cref="Build"/>
/// or accumulate elements via <see cref="Insert"/>; release with <see cref="Dispose"/>.
/// </summary>
/// <remarks>
/// The native tree indexes the bounds; the values stay in managed memory, so <typeparamref name="T"/>
/// may be any type. Like the .NET collections, a tree is not safe to mutate from one thread while
/// another uses it.
/// </remarks>
/// <typeparam name="T">Element value type.</typeparam>
public sealed class BvhTree3D<T> : IDisposable
{
    private readonly NativeCollectionHandle _handle;
    private readonly ValueTable<T> _values = new();
    private readonly NativeQuery.Convert<FfiRayHit, RayHit<T>> _toHit;

    private BvhTree3D(ulong handle, bool ownsHandle)
    {
        _handle = new NativeCollectionHandle(
            handle,
            ownsHandle ? static h => NativeMethods.acacia_collections_bvh_tree3d_dispose(h) : null
        );
        _toHit = ToHit;
    }

    internal static BvhTree3D<T> WrapBorrowed(ulong handle) => new(handle, ownsHandle: false);

    /// <summary>Create a tree with no elements.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public static BvhTree3D<T> Empty()
    {
        ulong handle = NativeMethods.acacia_collections_bvh_tree3d_build(IntPtr.Zero, IntPtr.Zero, 0);
        if (handle == 0)
            throw new InvalidOperationException("Failed to allocate native BvhTree3D.");
        return new BvhTree3D<T>(handle, ownsHandle: true);
    }

    /// <summary>
    /// Build a BVH from a sequence of <c>(Bounds, Value)</c> pairs. Empty inputs produce an empty tree.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// The native allocator returned null, or the native insert failed.
    /// </exception>
    public static BvhTree3D<T> Build(ReadOnlySpan<(Aabb3D Bounds, T Value)> elements)
    {
        BvhTree3D<T> tree = Empty();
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

    /// <summary>Insert an element with its bounding box. Triggers a BVH rebuild.</summary>
    /// <exception cref="InvalidOperationException">The native insert call failed.</exception>
    public BvhHandle Insert(Aabb3D aabb, T value) => _handle.WithHandle(nameof(BvhTree3D<T>), raw =>
        {
            unsafe
            {
                ulong id = _values.Add(value);
                FfiBvhHandle ffi;
                byte ok = NativeMethods.acacia_collections_bvh_tree3d_insert(raw, aabb.AsFfi(), id, (IntPtr)(&ffi));
                if (ok == 0)
                {
                    _values.Take(id);
                    throw new InvalidOperationException("BvhTree3D.Insert failed in native code.");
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
    public void InsertBatch(ReadOnlySpan<(Aabb3D Bounds, T Value)> elements) =>
        _values.InsertBatch<Aabb3D, FfiAabb3D>(
            _handle,
            nameof(BvhTree3D<T>),
            elements,
            static bounds => bounds.AsFfi(),
            static (raw, aabbs, ids, count) =>
                NativeMethods.acacia_collections_bvh_tree3d_insert_batch(raw, aabbs, ids, count)
        );

    /// <summary>Remove an element by handle. Triggers a BVH rebuild. Returns <c>false</c> for stale handles.</summary>
    public bool Remove(BvhHandle handle) => _handle.WithHandle(nameof(BvhTree3D<T>), raw =>
        {
            unsafe
            {
                ulong id;
                var ffi = new FfiBvhHandle { Index = handle.Index, Generation = handle.Generation };
                if (NativeMethods.acacia_collections_bvh_tree3d_remove(raw, ffi, (IntPtr)(&id)) == 0)
                    return false;
                _values.Take(id);
                return true;
            }
        });

    /// <summary>Move an element to <paramref name="newAabb"/>. No-op for stale handles.</summary>
    public void Update(BvhHandle handle, Aabb3D newAabb) => _handle.WithHandle(nameof(BvhTree3D<T>), raw =>
        {
            var ffi = new FfiBvhHandle { Index = handle.Index, Generation = handle.Generation };
            NativeMethods.acacia_collections_bvh_tree3d_update(raw, ffi, newAabb.AsFfi());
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
            nameof(BvhTree3D<T>),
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
            nameof(BvhTree3D<T>),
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
        (Vec3 Center, float Radius) state = SphereState(center, radius);
        return NativeQuery.IntoSpan<(Vec3 Center, float Radius), ulong, T>(
            _handle,
            nameof(BvhTree3D<T>),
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
        (Vec3 Center, float Radius) state = SphereState(center, radius);
        return NativeQuery.IntoList<(Vec3 Center, float Radius), ulong, T>(
            _handle,
            nameof(BvhTree3D<T>),
            in state,
            results,
            RunSphere,
            _values.Lookup
        );
    }

    /// <summary>
    /// Cast a ray through the tree. Writes as many hits as fit into <paramref name="results"/>, by
    /// ascending entry distance, and returns the total hit count, which exceeds
    /// <c>results.Length</c> when some did not fit.
    /// </summary>
    public int Raycast(Vector3 origin, Vector3 direction, float maxDistance, Span<RayHit<T>> results)
    {
        RayQuery state = RayState(origin, direction, maxDistance);
        return NativeQuery.IntoSpan<RayQuery, FfiRayHit, RayHit<T>>(
            _handle,
            nameof(BvhTree3D<T>),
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
    public int Raycast(Vector3 origin, Vector3 direction, float maxDistance, List<RayHit<T>> results)
    {
        RayQuery state = RayState(origin, direction, maxDistance);
        return NativeQuery.IntoList<RayQuery, FfiRayHit, RayHit<T>>(
            _handle,
            nameof(BvhTree3D<T>),
            in state,
            results,
            RunRaycast,
            _toHit
        );
    }

    /// <summary>Rebuild the BVH from the current live element set.</summary>
    public void Rebuild() =>
        _handle.WithHandle(nameof(BvhTree3D<T>), static raw =>
            NativeMethods.acacia_collections_bvh_tree3d_rebuild(raw)
        );

    /// <summary>Remove all elements.</summary>
    public void Clear()
    {
        _handle.WithHandle(nameof(BvhTree3D<T>), static raw => NativeMethods.acacia_collections_bvh_tree3d_clear(raw));
        _values.Clear();
    }

    /// <summary>Number of elements currently stored.</summary>
    public int Count =>
        _handle.WithHandle(nameof(BvhTree3D<T>), static raw => NativeMethods.acacia_collections_bvh_tree3d_len(raw));

    /// <summary>Whether the tree holds no elements.</summary>
    public bool IsEmpty => Count == 0;

    /// <summary>Release the native handle and the values the tree held.</summary>
    public void Dispose()
    {
        _handle.Dispose();
        _values.Clear();
    }

    private static RayQuery RayState(Vector3 origin, Vector3 direction, float maxDistance)
    {
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireNonZero(direction, nameof(direction));
        maxDistance = RuntimeReferenceGuards.RequirePositive(maxDistance, nameof(maxDistance));
        return (origin.AsFfi(), direction.AsFfi(), maxDistance);
    }

    private static (Vec3 Center, float Radius) SphereState(Vector3 center, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(center, nameof(center));
        return (center.AsFfi(), RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius)));
    }

    private static int RunSphere(ulong raw, in (Vec3 Center, float Radius) query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_bvh_tree3d_query_sphere(raw, query.Center, query.Radius, buffer, capacity);

    private static int RunAabb(ulong raw, in FfiAabb3D query, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_bvh_tree3d_query_aabb(raw, query, buffer, capacity);

    private static int RunRaycast(ulong raw, in RayQuery ray, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_bvh_tree3d_raycast(
            raw,
            ray.Origin,
            ray.Direction,
            ray.MaxDistance,
            buffer,
            capacity
        );

    private RayHit<T> ToHit(FfiRayHit hit) => new(_values.Get(hit.Value), hit.Distance);
}
