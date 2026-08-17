#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Net;
using System.Net.Sockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine.Http;

internal sealed class NativeHttpPumpGate
{
    private readonly SemaphoreSlim _gate = new(1, 1);

    internal bool TryEnter() => _gate.Wait(0);

    internal bool Enter(TimeSpan timeout, CancellationToken cancellationToken) =>
        _gate.Wait(timeout, cancellationToken);

    internal void Exit() => _gate.Release();
}

internal static class HttpNativeStatus
{
    internal static void ThrowIfError(uint status, string operation)
    {
        if (status == 0)
            return;
        throw new HttpServerException(operation, status, TakeLastError());
    }

    internal static void ConsumeLastError()
    {
        _ = TakeLastError();
    }

    private static unsafe string? TakeLastError()
    {
        int required = HttpNativeMethods.acacia_http_get_last_error(null, 0);
        if (required <= 1)
        {
            HttpNativeMethods.acacia_http_clear_error();
            return null;
        }
        if (required > 64 * 1024)
        {
            HttpNativeMethods.acacia_http_clear_error();
            return "native error detail exceeded the 64 KiB diagnostic limit";
        }

        byte[] buffer = ArrayPool<byte>.Shared.Rent(required);
        try
        {
            fixed (byte* output = buffer)
            {
                int written = HttpNativeMethods.acacia_http_get_last_error(output, buffer.Length);
                return written == required && buffer[written - 1] == 0
                    ? RuntimeReferenceGuards.StrictUtf8.GetString(buffer.AsSpan(0, written - 1))
                    : "native error detail changed during retrieval";
            }
        }
        finally
        {
            HttpNativeMethods.acacia_http_clear_error();
            ArrayPool<byte>.Shared.Return(buffer, clearArray: true);
        }
    }
}

public static class ServerHttpRuntimeBootstrap
{
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void Initialize()
    {
        HttpBackendProvider.InstallNative();
    }
}
#endif
