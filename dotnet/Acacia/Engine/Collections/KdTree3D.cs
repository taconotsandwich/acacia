using System.Numerics;

namespace Acacia.Engine.Collections;

/// <summary>
/// K-d tree for nearest-neighbor queries over a static point set. Built once via
/// <see cref="Build"/>; release with <see cref="Dispose"/>.
/// </summary>
/// <typeparam name="T">
/// Element value type. Must be <c>unmanaged</c> and at most 8 bytes (it is packed into a <c>ulong</c>
/// before crossing the FFI boundary).
/// </typeparam>
public sealed class KdTree3D<T> : IDisposable
    where T : unmanaged
{
    private readonly NativeCollectionHandle _handle;

    private KdTree3D(ulong handle, bool ownsHandle) =>
        _handle = new NativeCollectionHandle(
            handle,
            ownsHandle ? static h => NativeMethods.acacia_collections_kd_tree3d_dispose(h) : null
        );

    internal static KdTree3D<T> WrapBorrowed(ulong handle) => new(handle, ownsHandle: false);

    /// <summary>Create a tree with no points.</summary>
    /// <exception cref="InvalidOperationException">
    /// <c>sizeof(T) &gt; 8</c>, or the native allocator returned null.
    /// </exception>
    public static KdTree3D<T> Empty() => Build([]);

    /// <summary>
    /// Build a k-d tree from a sequence of <c>(Position, Value)</c> pairs. The input is consumed
    /// once; subsequent edits to the source span do not affect the tree.
    /// </summary>
    /// <exception cref="InvalidOperationException">
    /// <c>sizeof(T) &gt; 8</c>, or the native allocator returned null.
    /// </exception>
    public static KdTree3D<T> Build(ReadOnlySpan<(Vector3 Position, T Value)> points)
    {
        ValueMarshal.EnsureValueSizeFits<T>();

        int count = points.Length;
        unsafe
        {
            // Empty trees are valid; native side handles zero-count builds.
            if (count == 0)
            {
                ulong emptyHandle = NativeMethods.acacia_collections_kd_tree3d_build(IntPtr.Zero, IntPtr.Zero, 0);
                if (emptyHandle == 0)
                    throw new InvalidOperationException("Failed to allocate native KdTree3D.");
                return new KdTree3D<T>(emptyHandle, ownsHandle: true);
            }

            // Decompose the SoA / AoS input into parallel Vec3 and ulong arrays expected by the FFI.
            Span<Vec3> positions = count <= 64 ? stackalloc Vec3[count] : new Vec3[count];
            Span<ulong> values = count <= 64 ? stackalloc ulong[count] : new ulong[count];
            for (int i = 0; i < count; i++)
            {
                Vector3 p = points[i].Position;
                RuntimeReferenceGuards.RequireFinite(p, $"{nameof(points)}[{i}].Position");
                positions[i] = new Vec3
                {
                    X = p.X,
                    Y = p.Y,
                    Z = p.Z,
                };
                values[i] = ValueMarshal.PackValue(points[i].Value);
            }

            fixed (Vec3* pPositions = positions)
            fixed (ulong* pValues = values)
            {
                ulong handle = NativeMethods.acacia_collections_kd_tree3d_build(
                    (IntPtr)pPositions,
                    (IntPtr)pValues,
                    count
                );
                if (handle == 0)
                    throw new InvalidOperationException("Failed to allocate native KdTree3D.");
                return new KdTree3D<T>(handle, ownsHandle: true);
            }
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
            ToResult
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
            ToResult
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
            ToResult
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
            ToResult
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

    private static NearestResult3D<T> ToResult(FfiNearestResult3D result) =>
        new(ValueMarshal.UnpackValue<T>(result.Value), result.Position.FromFfi(), result.DistanceSq);
}
