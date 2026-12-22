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
                Vec3 ffiQuery = new()
                {
                    X = query.X,
                    Y = query.Y,
                    Z = query.Z,
                };
                FfiNearestResult3D ffi;
                byte ok = NativeMethods.acacia_collections_kd_tree3d_nearest(raw, ffiQuery, (IntPtr)(&ffi));
                if (ok == 0)
                    return (NearestResult3D<T>?)null;

                return new NearestResult3D<T>(
                    ValueMarshal.UnpackValue<T>(ffi.Value),
                    new Vector3(ffi.Position.X, ffi.Position.Y, ffi.Position.Z),
                    ffi.DistanceSq
                );
            }
        });

    /// <summary>
    /// Find the <paramref name="k"/> nearest points to <paramref name="query"/>, ordered by ascending
    /// squared distance. Writes up to <c>min(k, results.Length)</c> results and returns the count.
    /// </summary>
    public int KNearest(Vector3 query, int k, Span<NearestResult3D<T>> results)
    {
        ulong raw = _handle.Acquire(nameof(KdTree3D<T>), out bool retained);
        try
        {
            RuntimeReferenceGuards.RequireFinite(query, nameof(query));
            if (k < 0)
                throw new ArgumentOutOfRangeException(nameof(k), k, $"{nameof(k)} must be non-negative.");
            if (k == 0 || results.IsEmpty)
                return 0;

            unsafe
            {
                Vec3 ffiQuery = new()
                {
                    X = query.X,
                    Y = query.Y,
                    Z = query.Z,
                };
                int cap = Math.Min(k, results.Length);
                Span<FfiNearestResult3D> scratch =
                    cap <= 32 ? stackalloc FfiNearestResult3D[cap] : new FfiNearestResult3D[cap];
                fixed (FfiNearestResult3D* p = scratch)
                {
                    int written = NativeMethods.acacia_collections_kd_tree3d_k_nearest(
                        raw,
                        ffiQuery,
                        k,
                        (IntPtr)p,
                        cap
                    );
                    UnpackResults(scratch[..written], results[..written]);
                    return written;
                }
            }
        }
        finally
        {
            if (retained)
                _handle.DangerousRelease();
        }
    }

    /// <summary>
    /// Find every point within <paramref name="radius"/> of <paramref name="query"/>. Writes up to
    /// <c>results.Length</c> results and returns the count (truncated if the buffer is smaller than the match set).
    /// </summary>
    public int WithinRadius(Vector3 query, float radius, Span<NearestResult3D<T>> results)
    {
        ulong raw = _handle.Acquire(nameof(KdTree3D<T>), out bool retained);
        try
        {
            RuntimeReferenceGuards.RequireFinite(query, nameof(query));
            radius = RuntimeReferenceGuards.RequireNonNegative(radius, nameof(radius));
            if (results.IsEmpty)
                return 0;

            unsafe
            {
                Vec3 ffiQuery = new()
                {
                    X = query.X,
                    Y = query.Y,
                    Z = query.Z,
                };
                int cap = results.Length;
                Span<FfiNearestResult3D> scratch =
                    cap <= 32 ? stackalloc FfiNearestResult3D[cap] : new FfiNearestResult3D[cap];
                fixed (FfiNearestResult3D* p = scratch)
                {
                    int written = NativeMethods.acacia_collections_kd_tree3d_within_radius(
                        raw,
                        ffiQuery,
                        radius,
                        (IntPtr)p,
                        cap
                    );
                    UnpackResults(scratch[..written], results[..written]);
                    return written;
                }
            }
        }
        finally
        {
            if (retained)
                _handle.DangerousRelease();
        }
    }

    /// <summary>Number of points in the tree.</summary>
    public int Count =>
        _handle.WithHandle(nameof(KdTree3D<T>), static raw => NativeMethods.acacia_collections_kd_tree3d_len(raw));

    /// <summary>Release the native handle.</summary>
    public void Dispose() => _handle.Dispose();

    private static void UnpackResults(ReadOnlySpan<FfiNearestResult3D> source, Span<NearestResult3D<T>> destination)
    {
        for (int i = 0; i < source.Length; i++)
        {
            FfiNearestResult3D r = source[i];
            destination[i] = new NearestResult3D<T>(
                ValueMarshal.UnpackValue<T>(r.Value),
                new Vector3(r.Position.X, r.Position.Y, r.Position.Z),
                r.DistanceSq
            );
        }
    }
}
