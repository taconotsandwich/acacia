using System.Buffers;
using System.Runtime.CompilerServices;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Collections;

/// <summary>
/// Internal helpers for packing C# unmanaged values into the <c>ulong</c>
/// payloads the native collections FFI expects.
/// </summary>
internal static class ValueMarshal
{
    /// <summary>
    /// Validate that <typeparamref name="T"/> fits inside a <see cref="ulong"/>. The native side
    /// stores values as <c>u64</c>, so larger user types cannot round-trip without truncation.
    /// </summary>
    public static void EnsureValueSizeFits<T>()
        where T : unmanaged
    {
        int size = Unsafe.SizeOf<T>();
        if (size > sizeof(ulong))
            throw new InvalidOperationException(
                "acacia-collections wrappers require sizeof(T) <= 8 bytes for FFI marshaling; got "
                    + $"sizeof({typeof(T).Name}) = {size}."
            );
    }

    /// <summary>
    /// Pack an unmanaged value of size &lt;= 8 bytes into a <see cref="ulong"/>, zeroing the
    /// high bytes when <c>sizeof(T)</c> is smaller. Round-trips exactly through <see cref="UnpackValue{T}"/>.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static ulong PackValue<T>(T value)
        where T : unmanaged
    {
        ulong packed = 0;
        Unsafe.WriteUnaligned(ref Unsafe.As<ulong, byte>(ref packed), value);
        return packed;
    }

    /// <summary>
    /// Inverse of <see cref="PackValue{T}"/>. Reads the low <c>sizeof(T)</c> bytes of <paramref name="packed"/>.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static T UnpackValue<T>(ulong packed)
        where T : unmanaged
    {
        return Unsafe.ReadUnaligned<T>(ref Unsafe.As<ulong, byte>(ref packed));
    }

    /// <summary>
    /// A native batch insert: takes <paramref name="count"/> boxes and packed values as parallel
    /// arrays and returns nonzero when it inserted them all.
    /// </summary>
    internal delegate byte NativeBatchInsert(ulong handle, IntPtr aabbs, IntPtr values, int count);

    /// <summary>
    /// Packs <paramref name="elements"/> into parallel arrays and hands them to
    /// <paramref name="insert"/>, which inserts all of them or none.
    /// </summary>
    /// <exception cref="InvalidOperationException">The native insert refused the batch.</exception>
    internal static unsafe void InsertBatch<T>(
        NativeCollectionHandle handle,
        string ownerType,
        ReadOnlySpan<(Aabb3D Bounds, T Value)> elements,
        NativeBatchInsert insert
    )
        where T : unmanaged
    {
        ulong raw = handle.Acquire(ownerType, out bool retained);
        FfiAabb3D[] aabbs = ArrayPool<FfiAabb3D>.Shared.Rent(elements.Length);
        ulong[] values = ArrayPool<ulong>.Shared.Rent(elements.Length);
        try
        {
            for (int i = 0; i < elements.Length; i++)
            {
                aabbs[i] = elements[i].Bounds.AsFfi();
                values[i] = PackValue(elements[i].Value);
            }
            fixed (FfiAabb3D* pAabbs = aabbs)
            fixed (ulong* pValues = values)
            {
                if (insert(raw, (IntPtr)pAabbs, (IntPtr)pValues, elements.Length) == 0)
                    throw new InvalidOperationException($"{ownerType}.InsertBatch failed in native code.");
            }
        }
        finally
        {
            ArrayPool<ulong>.Shared.Return(values);
            ArrayPool<FfiAabb3D>.Shared.Return(aabbs);
            if (retained)
                handle.DangerousRelease();
        }
    }
}
