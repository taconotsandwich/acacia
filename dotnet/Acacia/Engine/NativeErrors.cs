namespace Acacia.Engine;

internal static class NativeErrors
{
    internal static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status == StatusCode.Unsupported)
            throw new PlatformNotSupportedException(Describe(message, status));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(Describe(message, status));
    }

    /// <summary>
    /// Reports a write of a whole component: values the component refuses are the
    /// caller's bad argument, anything else is <see cref="ThrowIfFailed"/>'s.
    /// </summary>
    internal static void ThrowIfRefused(StatusCode status, string message)
    {
        if (status == StatusCode.InvalidArgument)
            throw new ArgumentException(Describe(message, status), "value");
        ThrowIfFailed(status, message);
    }

    internal static string Describe(string message, StatusCode status) => Describe(message, status, TakeLastError());

    internal static string Describe(string message, StatusCode status, string? detail) =>
        string.IsNullOrEmpty(detail) ? $"{message}: {status}" : $"{message}: {status} ({detail})";

    internal static string Describe(string message)
    {
        var detail = TakeLastError();
        return string.IsNullOrEmpty(detail) ? message : $"{message} ({detail})";
    }

    /// <summary>
    /// The typed error the last failed native call was refused with, or null when it named none. Take it before the
    /// last error's text, whose read clears both.
    /// </summary>
    internal static (RefusalKind Kind, byte Error)? TakeRefusal()
    {
        uint refusal = NativeMethods.acacia_error_take_refusal();
        return refusal == uint.MaxValue ? null : ((RefusalKind)(refusal >> 8), (byte)refusal);
    }

    internal static unsafe string? TakeLastError() =>
        TakeLastError(&NativeMethods.acacia_error_get_last, &NativeMethods.acacia_error_clear);

    /// <summary>
    /// Read and clear a native library's last error; null when none is set.
    /// <paramref name="read"/> follows <c>acacia_error_get_last</c>: it returns the
    /// message size including its NUL terminator (1 when no error is set) and writes
    /// nothing when the buffer is smaller than that.
    /// </summary>
    internal static unsafe string? TakeLastError(delegate* <IntPtr, int, int> read, delegate* <void> clear)
    {
        Span<byte> buffer = stackalloc byte[1024];
        int size;
        while (true)
        {
            fixed (byte* ptr = buffer)
                size = read((IntPtr)ptr, buffer.Length);
            if (size <= buffer.Length)
                break;
            buffer = new byte[size];
        }
        clear();

        return size <= 1 ? null : RuntimeReferenceGuards.StrictUtf8.GetString(buffer[..(size - 1)]);
    }
}
