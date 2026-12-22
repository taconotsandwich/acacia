using System.Runtime.CompilerServices;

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
}
