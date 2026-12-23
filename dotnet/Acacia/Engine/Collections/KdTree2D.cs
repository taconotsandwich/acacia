using System.Numerics;

namespace Acacia.Engine.Collections;

/// <summary>
/// K-d tree for nearest-neighbor queries over a static 2D point set. Built once via
/// <see cref="Build"/>; release with <see cref="Dispose"/>.
/// </summary>
/// <remarks>
/// The native tree indexes the points; the values stay in managed memory, so <typeparamref name="T"/>
/// may be any type.
/// </remarks>
/// <typeparam name="T">Element value type.</typeparam>
public sealed class KdTree2D<T> : IDisposable
{
    private readonly NativeCollectionHandle _handle;

    /// <summary>The point values, indexed by the id each native point carries: its build index.</summary>
    private readonly T[] _values;
    private readonly NativeQuery.Convert<FfiNearestResult2D, NearestResult2D<T>> _toResult;

    private KdTree2D(ulong handle, bool ownsHandle, T[] values)
    {
        _handle = new NativeCollectionHandle(
            handle,
            ownsHandle ? static h => NativeMethods.acacia_collections_kd_tree2d_dispose(h) : null
        );
        _values = values;
        _toResult = ToResult;
    }

    internal static KdTree2D<T> WrapBorrowed(ulong handle) => new(handle, ownsHandle: false, []);

    /// <summary>Create a tree with no points.</summary>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public static KdTree2D<T> Empty() => Build([]);

    /// <summary>
    /// Build a k-d tree from a sequence of <c>(Position, Value)</c> pairs. The input is consumed
    /// once; subsequent edits to the source span do not affect the tree.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">A position is not finite.</exception>
    /// <exception cref="InvalidOperationException">The native allocator returned null.</exception>
    public static unsafe KdTree2D<T> Build(ReadOnlySpan<(Vector2 Position, T Value)> points)
    {
        int count = points.Length;
        var positions = new Vec2[count];
        var ids = new ulong[count];
        var values = new T[count];
        for (int i = 0; i < count; i++)
        {
            RuntimeReferenceGuards.RequireFinite(points[i].Position, $"{nameof(points)}[{i}].Position");
            positions[i] = points[i].Position.AsFfi();
            ids[i] = (ulong)i;
            values[i] = points[i].Value;
        }

        fixed (Vec2* pPositions = positions)
        fixed (ulong* pIds = ids)
        {
            ulong handle = NativeMethods.acacia_collections_kd_tree2d_build((IntPtr)pPositions, (IntPtr)pIds, count);
            if (handle == 0)
                throw new InvalidOperationException("Failed to allocate native KdTree2D.");
            return new KdTree2D<T>(handle, ownsHandle: true, values);
        }
    }

    /// <summary>
    /// Find the single nearest point to <paramref name="query"/>. Returns <c>null</c> when the tree is empty.
    /// </summary>
    public NearestResult2D<T>? Nearest(Vector2 query) => _handle.WithHandle(nameof(KdTree2D<T>), raw =>
        {
            RuntimeReferenceGuards.RequireFinite(query, nameof(query));
            unsafe
            {
                FfiNearestResult2D ffi;
                byte ok = NativeMethods.acacia_collections_kd_tree2d_nearest(raw, query.AsFfi(), (IntPtr)(&ffi));
                return ok == 0 ? (NearestResult2D<T>?)null : ToResult(ffi);
            }
        });

    /// <summary>
    /// Find the <paramref name="k"/> nearest points to <paramref name="query"/>, ordered by ascending
    /// squared distance. Writes as many as fit into <paramref name="results"/> and returns how many
    /// there are, <c>Math.Min(k, Count)</c>, which exceeds <c>results.Length</c> when some did not fit.
    /// </summary>
    public int KNearest(Vector2 query, int k, Span<NearestResult2D<T>> results)
    {
        (Vec2 Query, int K) state = KNearestState(query, k);
        return NativeQuery.IntoSpan<(Vec2 Query, int K), FfiNearestResult2D, NearestResult2D<T>>(
            _handle,
            nameof(KdTree2D<T>),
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
    public int KNearest(Vector2 query, int k, List<NearestResult2D<T>> results)
    {
        (Vec2 Query, int K) state = KNearestState(query, k);
        return NativeQuery.IntoList<(Vec2 Query, int K), FfiNearestResult2D, NearestResult2D<T>>(
            _handle,
            nameof(KdTree2D<T>),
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
    public int WithinRadius(Vector2 query, float radius, Span<NearestResult2D<T>> results)
    {
        (Vec2 Query, float Radius) state = WithinRadiusState(query, radius);
        return NativeQuery.IntoSpan<(Vec2 Query, float Radius), FfiNearestResult2D, NearestResult2D<T>>(
            _handle,
            nameof(KdTree2D<T>),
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
    public int WithinRadius(Vector2 query, float radius, List<NearestResult2D<T>> results)
    {
        (Vec2 Query, float Radius) state = WithinRadiusState(query, radius);
        return NativeQuery.IntoList<(Vec2 Query, float Radius), FfiNearestResult2D, NearestResult2D<T>>(
            _handle,
            nameof(KdTree2D<T>),
            in state,
            results,
            RunWithinRadius,
            _toResult
        );
    }

    /// <summary>Number of points in the tree.</summary>
    public int Count =>
        _handle.WithHandle(nameof(KdTree2D<T>), static raw => NativeMethods.acacia_collections_kd_tree2d_len(raw));

    /// <summary>Whether the tree holds no points.</summary>
    public bool IsEmpty => Count == 0;

    /// <summary>Release the native handle.</summary>
    public void Dispose() => _handle.Dispose();

    private static (Vec2 Query, int K) KNearestState(Vector2 query, int k)
    {
        RuntimeReferenceGuards.RequireFinite(query, nameof(query));
        if (k < 0)
            throw new ArgumentOutOfRangeException(nameof(k), k, $"{nameof(k)} must be non-negative.");
        return (query.AsFfi(), k);
    }

    private static (Vec2 Query, float Radius) WithinRadiusState(Vector2 query, float radius)
    {
        RuntimeReferenceGuards.RequireFinite(query, nameof(query));
        return (query.AsFfi(), RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius)));
    }

    private static int RunKNearest(ulong raw, in (Vec2 Query, int K) state, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_kd_tree2d_k_nearest(raw, state.Query, state.K, buffer, capacity);

    private static int RunWithinRadius(ulong raw, in (Vec2 Query, float Radius) state, IntPtr buffer, int capacity) =>
        NativeMethods.acacia_collections_kd_tree2d_within_radius(raw, state.Query, state.Radius, buffer, capacity);

    private NearestResult2D<T> ToResult(FfiNearestResult2D result) =>
        new(_values[(int)result.Value], result.Position.FromFfi(), result.DistanceSq);
}
