using System.Numerics;

namespace Acacia.Engine.Collections;

/// <summary>
/// K-d tree for nearest-neighbor queries over a static point set. Built once via
/// <see cref="Build"/>; release with <see cref="Dispose"/>.
/// </summary>
/// <remarks>
/// The native tree indexes the points; the values stay in managed memory, so <typeparamref name="T"/>
/// may be any type.
/// </remarks>
/// <typeparam name="T">Element value type.</typeparam>
public sealed class KdTree3D<T> : IDisposable
{
    private readonly NativeCollectionHandle _handle;

    /// <summary>The point values, indexed by the id each native point carries: its build index.</summary>
    private readonly T[] _values;
    private readonly NativeQuery.Convert<FfiNearestResult3D, NearestResult3D<T>> _toResult;

    private KdTree3D(ulong handle, bool ownsHandle, T[] values)
    {
        _handle = new NativeCollectionHandle(
            handle,
            ownsHandle ? static h => NativeMethods.acacia_collections_kd_tree3d_dispose(h) : null
        );
        _values = values;
        _toResult = ToResult;
    }

    internal static KdTree3D<T> WrapBorrowed(ulong handle) => new(handle, ownsHandle: false, []);

    /// <summary>Create a tree with no points.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public static KdTree3D<T> Empty() => Build([]);

    /// <summary>
    /// Build a k-d tree from a sequence of <c>(Position, Value)</c> pairs. The input is consumed
    /// once; subsequent edits to the source span do not affect the tree.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">A position is not finite.</exception>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public static unsafe KdTree3D<T> Build(ReadOnlySpan<(Vector3 Position, T Value)> points)
    {
        int count = points.Length;
        var positions = new Vec3[count];
        var ids = new ulong[count];
        var values = new T[count];
        for (int i = 0; i < count; i++)
        {
            RuntimeReferenceGuards.RequireFinite(points[i].Position, $"{nameof(points)}[{i}].Position");
            positions[i] = points[i].Position.AsFfi();
            ids[i] = (ulong)i;
            values[i] = points[i].Value;
        }

        fixed (Vec3* pPositions = positions)
        fixed (ulong* pIds = ids)
        {
            ulong handle = NativeMethods.acacia_collections_kd_tree3d_build((IntPtr)pPositions, (IntPtr)pIds, count);
            if (handle == 0)
                throw new InvalidOperationException("Failed to allocate native KdTree3D.");
            return new KdTree3D<T>(handle, ownsHandle: true, values);
        }
    }

    /// <summary>
    /// Find the single nearest point to <paramref name="query"/>. Returns <c>null</c> when the tree is empty.
    /// </summary>
    public NearestResult3D<T>? Nearest(Vector3 query) => _handle.WithHandle(nameof(KdTree3D<T>), raw =>
        {
            RuntimeReferenceGuards.RequireFinite(query, nameof(query));
            unsafe
            {
                FfiNearestResult3D ffi;
                byte ok = NativeMethods.acacia_collections_kd_tree3d_nearest(raw, query.AsFfi(), (IntPtr)(&ffi));
                return ok == 0 ? (NearestResult3D<T>?)null : ToResult(ffi);
            }
        });

    /// <summary>
    /// Find the <paramref name="k"/> nearest points to <paramref name="query"/>, ordered by ascending
    /// squared distance. Writes as many as fit into <paramref name="results"/> and returns how many
    /// there are, <c>Math.Min(k, Count)</c>, which exceeds <c>results.Length</c> when some did not fit.
    /// </summary>
    public int KNearest(Vector3 query, int k, Span<NearestResult3D<T>> results)
    {
        (Vec3 Query, int K) state = KNearestState(query, k);
        return NativeQuery.IntoSpan<(Vec3 Query, int K), FfiNearestResult3D, NearestResult3D<T>>(
            _handle,
            nameof(KdTree3D<T>),
            in state,
            results,
            RunKNearest,
            _toResult
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with the <paramref name="k"/> nearest points to
    /// <paramref name="query"/>, ordered by ascending squared distance. Returns how many there are,
    /// <c>Math.Min(k, Count)</c>.
    /// </summary>
    public int KNearest(Vector3 query, int k, List<NearestResult3D<T>> results)
    {
        (Vec3 Query, int K) state = KNearestState(query, k);
        return NativeQuery.IntoList<(Vec3 Query, int K), FfiNearestResult3D, NearestResult3D<T>>(
            _handle,
            nameof(KdTree3D<T>),
            in state,
            results,
            RunKNearest,
            _toResult
        );
    }

    /// <summary>
    /// Find every point within <paramref name="radius"/> of <paramref name="query"/>, unordered.
    /// Writes as many as fit into <paramref name="results"/> and returns the total match count,
    /// which exceeds <c>results.Length</c> when some did not fit.
    /// </summary>
    public int WithinRadius(Vector3 query, float radius, Span<NearestResult3D<T>> results)
    {
        (Vec3 Query, float Radius) state = WithinRadiusState(query, radius);
        return NativeQuery.IntoSpan<(Vec3 Query, float Radius), FfiNearestResult3D, NearestResult3D<T>>(
            _handle,
            nameof(KdTree3D<T>),
            in state,
            results,
            RunWithinRadius,
            _toResult
        );
    }

    /// <summary>
    /// Clear <paramref name="results"/> and fill it with every point within <paramref name="radius"/>
    /// of <paramref name="query"/>, unordered. Returns the match count.
    /// </summary>
    public int WithinRadius(Vector3 query, float radius, List<NearestResult3D<T>> results)
    {
        (Vec3 Query, float Radius) state = WithinRadiusState(query, radius);
        return NativeQuery.IntoList<(Vec3 Query, float Radius), FfiNearestResult3D, NearestResult3D<T>>(
            _handle,
            nameof(KdTree3D<T>),
            in state,
            results,
            RunWithinRadius,
            _toResult
        );
    }

    /// <summary>Number of points in the tree.</summary>
    public int Count =>
        _handle.WithHandle(nameof(KdTree3D<T>), static raw => NativeMethods.acacia_collections_kd_tree3d_len(raw));

    /// <summary>Whether the tree holds no points.</summary>
    public bool IsEmpty => Count == 0;

    /// <summary>Release the native handle.</summary>
    public void Dispose() => _handle.Dispose();

    private static (Vec3 Query, int K) KNearestState(Vector3 query, int k)
    {
        RuntimeReferenceGuards.RequireFinite(query, nameof(query));
        if (k < 0)
            throw new ArgumentOutOfRangeException(nameof(k), k, $"{nameof(k)} must be non-negative.");
        return (query.AsFfi(), k);
    }

    private static (Vec3 Query, float Radius) WithinRadiusState(Vector3 query, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(query, nameof(query));
        return (query.AsFfi(), RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius)));
    }

    private static int RunKNearest(ulong raw, in (Vec3 Query, int K) state, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_kd_tree3d_k_nearest(raw, state.Query, state.K, buffer, capacity);

    private static int RunWithinRadius(ulong raw, in (Vec3 Query, float Radius) state, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_kd_tree3d_within_radius(raw, state.Query, state.Radius, buffer, capacity);

    private NearestResult3D<T> ToResult(FfiNearestResult3D result) =>
        new(_values[(int)result.Value], result.Position.FromFfi(), result.DistanceSq);
}
