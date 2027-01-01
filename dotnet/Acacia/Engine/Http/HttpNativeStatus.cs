#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Buffers;

namespace Acacia.Engine.Http;

internal static class HttpNativeStatus
{
    internal static void ThrowIfError(uint status, string operation)
    {
        if (status == 0)
            return;
        throw Failure(status, operation, TakeLastError());
    }

    /// <summary>
    /// As <see cref="ThrowIfError"/>, for an operation imported from the engine library: the detail is that library's
    /// last error.
    /// </summary>
    internal static void ThrowIfEngineError(uint status, string operation)
    {
        if (status != 0)
            throw Failure(status, operation, NativeErrors.TakeLastError());
    }

    private static HttpServerException Failure(uint status, string operation, string? detail) =>
        new(
            ErrorOf(status),
            string.IsNullOrEmpty(detail)
                ? $"{operation} failed with native status {status}."
                : $"{operation} failed with native status {status}: {detail}"
        );

    private static HttpServerError ErrorOf(uint status) =>
        status switch
        {
            (uint)StatusCode.InvalidArgument => HttpServerError.InvalidConfig,
            200 => HttpServerError.AlreadyRunning,
            201 => HttpServerError.NotRunning,
            202 => HttpServerError.Backpressure,
            203 or 205 or 206 => HttpServerError.StaleRequest,
            207 => HttpServerError.RouteConflict,
            208 => HttpServerError.BindFailed,
            209 => HttpServerError.InvalidResponse,
            210 or 211 => HttpServerError.WorldUnavailable,
            _ => HttpServerError.Runtime,
        };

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
