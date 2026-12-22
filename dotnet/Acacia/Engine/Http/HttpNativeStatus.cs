#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Buffers;

namespace Acacia.Engine.Http;

internal static class HttpNativeStatus
{
    internal static void ThrowIfError(uint status, string operation)
    {
        if (status == 0)
            return;
        throw new HttpServerException(operation, status, TakeLastError());
    }

    /// <summary>
    /// As <see cref="ThrowIfError"/>, for an operation imported from the engine library: the detail is that library's
    /// last error.
    /// </summary>
    internal static void ThrowIfEngineError(uint status, string operation)
    {
        if (status != 0)
            throw new HttpServerException(operation, status, NativeErrors.TakeLastError());
    }

    internal static void ConsumeLastError()
    {
        _ = TakeLastError();
    }

    private static unsafe string? TakeLastError()
    {
        int required = NativeMethods.acacia_http_get_last_error(IntPtr.Zero, 0);
        if (required <= 1)
        {
            NativeMethods.acacia_http_clear_error();
            return null;
        }
        if (required > 64 * 1024)
        {
            NativeMethods.acacia_http_clear_error();
            return "native error detail exceeded the 64 KiB diagnostic limit";
        }

        byte[] buffer = ArrayPool<byte>.Shared.Rent(required);
        try
        {
            fixed (byte* output = buffer)
            {
                int written = NativeMethods.acacia_http_get_last_error((IntPtr)output, buffer.Length);
                return written == required && buffer[written - 1] == 0
                    ? RuntimeReferenceGuards.StrictUtf8.GetString(buffer.AsSpan(0, written - 1))
                    : "native error detail changed during retrieval";
            }
        }
        finally
        {
            NativeMethods.acacia_http_clear_error();
            ArrayPool<byte>.Shared.Return(buffer, clearArray: true);
        }
    }
}
#endif
