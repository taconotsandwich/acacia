using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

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
    public static void EnsureValueSizeFits<T>() where T : unmanaged
    {
        int size = Unsafe.SizeOf<T>();
        if (size > sizeof(ulong))
            throw new InvalidOperationException(
                $"acacia-collections wrappers require sizeof(T) <= 8 bytes for FFI marshaling; got sizeof({typeof(T).Name}) = {size}.");
    }

    /// <summary>
    /// Pack an unmanaged value of size &lt;= 8 bytes into a <see cref="ulong"/>, zeroing the
    /// high bytes when <c>sizeof(T)</c> is smaller. Round-trips exactly through <see cref="UnpackValue{T}"/>.
    /// </summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static ulong PackValue<T>(T value) where T : unmanaged
    {
        ulong packed = 0;
        Unsafe.WriteUnaligned(ref Unsafe.As<ulong, byte>(ref packed), value);
        return packed;
    }

    /// <summary>Inverse of <see cref="PackValue{T}"/>. Reads the low <c>sizeof(T)</c> bytes of <paramref name="packed"/>.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static T UnpackValue<T>(ulong packed) where T : unmanaged
    {
        return Unsafe.ReadUnaligned<T>(ref Unsafe.As<ulong, byte>(ref packed));
    }

    /// <summary>
    /// Unpack a span of <see cref="ulong"/> payloads into a destination span of <typeparamref name="T"/>.
    /// Spans must be the same length.
    /// </summary>
    public static void UnpackInto<T>(ReadOnlySpan<ulong> source, Span<T> destination) where T : unmanaged
    {
        if (source.Length != destination.Length)
            throw new ArgumentException("Span lengths must match.", nameof(destination));

        for (int i = 0; i < source.Length; i++)
            destination[i] = UnpackValue<T>(source[i]);
    }

    internal delegate int NativeIdsQuery<TState>(ulong nativeHandle, in TState state, IntPtr buffer, int capacity);

    internal static unsafe int QueryIds<T, TState>(
        NativeCollectionHandle handle,
        string ownerType,
        in TState state,
        Span<T> results,
        NativeIdsQuery<TState> query) where T : unmanaged
    {
        ulong raw = handle.Acquire(ownerType, out bool retained);
        try
        {
            if (results.IsEmpty) return 0;
            int len = results.Length;
            Span<ulong> scratch = len <= 64 ? stackalloc ulong[len] : new ulong[len];
            fixed (ulong* p = scratch)
            {
                int written = query(raw, in state, (IntPtr)p, len);
                UnpackInto(scratch[..written], results[..written]);
                return written;
            }
        }
        finally
        {
            if (retained) handle.DangerousRelease();
        }
    }
}

internal sealed class NativeCollectionHandle : SafeHandle
{
    private readonly Action<ulong>? _release;

    internal NativeCollectionHandle(ulong handle, Action<ulong>? release)
        : base(IntPtr.Zero, release is not null)
    {
        if (handle == 0)
            throw new ArgumentException("Handle must not be zero.", nameof(handle));
        SetHandle(unchecked((nint)handle));
        _release = release;
    }

    public override bool IsInvalid => handle == IntPtr.Zero;

    protected override bool ReleaseHandle()
    {
        _release?.Invoke(unchecked((ulong)(nint)handle));
        return true;
    }

    internal void ThrowIfDisposed(string ownerType)
    {
        if (IsClosed || IsInvalid)
            throw new ObjectDisposedException(ownerType);
    }

    internal ulong Acquire(string ownerType, out bool retained)
    {
        ThrowIfDisposed(ownerType);
        retained = false;
        try
        {
            DangerousAddRef(ref retained);
            return unchecked((ulong)(nint)DangerousGetHandle());
        }
        catch (ObjectDisposedException)
        {
            throw new ObjectDisposedException(ownerType);
        }
    }

    internal TResult WithHandle<TResult>(string ownerType, Func<ulong, TResult> action)
    {
        ulong raw = Acquire(ownerType, out bool retained);
        try { return action(raw); }
        finally { if (retained) DangerousRelease(); }
    }

    internal void WithHandle(string ownerType, Action<ulong> action)
    {
        ulong raw = Acquire(ownerType, out bool retained);
        try { action(raw); }
        finally { if (retained) DangerousRelease(); }
    }
}
