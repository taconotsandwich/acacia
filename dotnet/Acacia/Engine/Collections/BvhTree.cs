using System.Numerics;
using System.Runtime.CompilerServices;

using Acacia.Engine;

namespace Acacia.Engine.Collections;

/// <summary>
/// Bounding-volume hierarchy for overlap and raycast queries. Build via <see cref="Build"/>
/// or accumulate elements via <see cref="Insert"/>; release with <see cref="Dispose"/>.
/// </summary>
/// <typeparam name="T">
/// Element value type. Must be <c>unmanaged</c> and at most 8 bytes (it is packed into a <c>ulong</c>
/// before crossing the FFI boundary).
/// </typeparam>
public sealed class BvhTree<T> : IDisposable where T : unmanaged
{
    private IntPtr _handle;
    private readonly bool _ownsHandle;

    private BvhTree(IntPtr handle, bool ownsHandle)
    {
        if (handle == IntPtr.Zero)
            throw new ArgumentException("Handle must not be zero.", nameof(handle));
        _handle = handle;
        _ownsHandle = ownsHandle;
    }

    internal static BvhTree<T> WrapBorrowed(IntPtr handle) => new(handle, ownsHandle: false);

    /// <summary>
    /// Build a BVH from a sequence of <c>(Bounds, Value)</c> pairs. Empty inputs produce an empty tree.
    /// </summary>
    /// <exception cref="InvalidOperationException"><c>sizeof(T) &gt; 8</c>, or the native allocator returned null.</exception>
    public static BvhTree<T> Build(ReadOnlySpan<(Aabb3D Bounds, T Value)> elements)
    {
        ValueMarshal.EnsureValueSizeFits<T>();

        int count = elements.Length;
        unsafe
        {
            if (count == 0)
            {
                IntPtr emptyHandle = NativeMethods.acacia_collections_bvh_tree_build(
                    IntPtr.Zero, IntPtr.Zero, 0);
                if (emptyHandle == IntPtr.Zero)
                    throw new InvalidOperationException("Failed to allocate native BvhTree.");
                return new BvhTree<T>(emptyHandle, ownsHandle: true);
            }

            Span<FfiAabb3D> aabbs = count <= 32 ? stackalloc FfiAabb3D[count] : new FfiAabb3D[count];
            Span<ulong> values = count <= 64 ? stackalloc ulong[count] : new ulong[count];
            for (int i = 0; i < count; i++)
            {
                aabbs[i] = elements[i].Bounds.AsFfi();
                values[i] = ValueMarshal.PackValue(elements[i].Value);
            }

            fixed (FfiAabb3D* pAabbs = aabbs)
            fixed (ulong* pValues = values)
            {
                IntPtr handle = NativeMethods.acacia_collections_bvh_tree_build(
                    (IntPtr)pAabbs, (IntPtr)pValues, count);
                if (handle == IntPtr.Zero)
                    throw new InvalidOperationException("Failed to allocate native BvhTree.");
                return new BvhTree<T>(handle, ownsHandle: true);
            }
        }
    }

    /// <summary>Insert an element with its bounding box. Triggers a BVH rebuild.</summary>
    /// <exception cref="InvalidOperationException">The native insert call failed.</exception>
    public BvhHandle Insert(Aabb3D aabb, T value)
    {
        ThrowIfDisposed();
        unsafe
        {
            FfiBvhHandle ffi;
            byte ok = NativeMethods.acacia_collections_bvh_tree_insert(
                _handle,
                aabb.AsFfi(),
                ValueMarshal.PackValue(value),
                (IntPtr)(&ffi));
            if (ok == 0)
                throw new InvalidOperationException("BvhTree.Insert failed in native code.");
            return new BvhHandle(ffi.Index, ffi.Generation);
        }
    }

    /// <summary>Remove an element by handle. Triggers a BVH rebuild. Returns <c>false</c> for stale handles.</summary>
    public bool Remove(BvhHandle handle)
    {
        ThrowIfDisposed();
        unsafe
        {
            ulong outValue;
            var ffi = new FfiBvhHandle { Index = handle.Index, Generation = handle.Generation };
            return NativeMethods.acacia_collections_bvh_tree_remove(_handle, ffi, (IntPtr)(&outValue)) != 0;
        }
    }

    /// <summary>
    /// Find elements whose AABBs overlap <paramref name="query"/>. Writes up to
    /// <c>results.Length</c> values into <paramref name="results"/> and returns the number written.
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
                int written = NativeMethods.acacia_collections_bvh_tree_query_aabb(
                    _handle, ffiQuery, (IntPtr)p, len);
                ValueMarshal.UnpackInto(scratch[..written], results[..written]);
                return written;
            }
        }
    }

    /// <summary>
    /// Cast a ray through the tree and write hits ordered by ascending entry distance.
    /// Returns the number written (capped at <c>results.Length</c>).
    /// </summary>
    public int Raycast(Vector3 origin, Vector3 direction, float maxDistance, Span<RayHit<T>> results)
    {
        ThrowIfDisposed();
        RuntimeReferenceGuards.RequireFinite(origin, nameof(origin));
        RuntimeReferenceGuards.RequireNonZero(direction, nameof(direction));
        maxDistance = RuntimeReferenceGuards.RequirePositive(maxDistance, nameof(maxDistance));
        if (results.IsEmpty) return 0;

        unsafe
        {
            Vec3 ffiOrigin = new() { X = origin.X, Y = origin.Y, Z = origin.Z };
            Vec3 ffiDir = new() { X = direction.X, Y = direction.Y, Z = direction.Z };
            int cap = results.Length;
            Span<FfiRayHit> scratch = cap <= 32 ? stackalloc FfiRayHit[cap] : new FfiRayHit[cap];
            fixed (FfiRayHit* p = scratch)
            {
                int written = NativeMethods.acacia_collections_bvh_tree_raycast(
                    _handle, ffiOrigin, ffiDir, maxDistance, (IntPtr)p, cap);
                for (int i = 0; i < written; i++)
                    results[i] = new RayHit<T>(ValueMarshal.UnpackValue<T>(scratch[i].Value), scratch[i].Distance);
                return written;
            }
        }
    }

    /// <summary>Rebuild the BVH from the current live element set.</summary>
    public void Rebuild()
    {
        ThrowIfDisposed();
        NativeMethods.acacia_collections_bvh_tree_rebuild(_handle);
    }

    /// <summary>Remove all elements.</summary>
    public void Clear()
    {
        ThrowIfDisposed();
        NativeMethods.acacia_collections_bvh_tree_clear(_handle);
    }

    /// <summary>Number of elements currently stored.</summary>
    public int Count
    {
        get
        {
            ThrowIfDisposed();
            return NativeMethods.acacia_collections_bvh_tree_len(_handle);
        }
    }

    /// <summary>Release the native handle.</summary>
    public void Dispose()
    {
        if (_handle != IntPtr.Zero)
        {
            if (_ownsHandle)
                NativeMethods.acacia_collections_bvh_tree_dispose(_handle);
            _handle = IntPtr.Zero;
        }
        GC.SuppressFinalize(this);
    }

    ~BvhTree()
    {
        if (_handle != IntPtr.Zero)
        {
            if (_ownsHandle)
                NativeMethods.acacia_collections_bvh_tree_dispose(_handle);
            _handle = IntPtr.Zero;
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void ThrowIfDisposed()
    {
        if (_handle == IntPtr.Zero)
            throw new ObjectDisposedException(nameof(BvhTree<T>));
    }
}
