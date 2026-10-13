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

    internal static string Describe(string message, StatusCode status)
    {
        var detail = TakeLastError();
        return string.IsNullOrEmpty(detail)
            ? $"{message}: {status}"
            : $"{message}: {status} ({detail})";
    }

    internal static string Describe(string message)
    {
        var detail = TakeLastError();
        return string.IsNullOrEmpty(detail) ? message : $"{message} ({detail})";
    }

    internal static string? TakeLastError()
    {
        unsafe
        {
            Span<byte> buffer = stackalloc byte[1024];
            int len;
            fixed (byte* ptr = buffer)
            {
                len = NativeMethods.acacia_get_last_error((IntPtr)ptr, buffer.Length);
            }
            NativeMethods.acacia_clear_error();

            if (len <= 0)
                return null;

            return RuntimeReferenceGuards.StrictUtf8.GetString(buffer[..Math.Min(len, buffer.Length)]);
        }
    }
}
