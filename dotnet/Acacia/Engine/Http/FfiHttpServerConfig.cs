#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Runtime.InteropServices;

namespace Acacia.Engine.Http;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpServerConfig
{
    internal FfiHttpLimits Limits;
    internal ulong ShutdownGraceMilliseconds;

    internal static FfiHttpServerConfig From(HttpServerOptions options) =>
        new()
        {
            Limits = new FfiHttpLimits
            {
                MaxRequestTargetBytes = checked((ulong)options.MaxRequestTargetBytes),
                MaxRequestHeaders = checked((ulong)options.MaxRequestHeaders),
                MaxRequestHeaderBytes = checked((ulong)options.MaxRequestHeaderBytes),
                MaxRequestBodyBytes = checked((ulong)options.MaxRequestBodyBytes),
                MaxResponseHeaders = checked((ulong)options.MaxResponseHeaders),
                MaxResponseHeaderBytes = checked((ulong)options.MaxResponseHeaderBytes),
                MaxResponseBodyBytes = checked((ulong)options.MaxResponseBodyBytes),
                MaxPendingRequests = checked((ulong)options.MaxPendingRequests),
                MaxPendingBytes = checked((ulong)options.MaxPendingBytes),
                MaxConnections = checked((ulong)options.MaxConnections),
                MaxConcurrentRequests = checked((ulong)options.MaxConcurrentRequests),
                RequestTimeoutMilliseconds = checked((ulong)Math.Ceiling(options.RequestTimeout.TotalMilliseconds)),
            },
            ShutdownGraceMilliseconds = checked((ulong)Math.Ceiling(options.ShutdownTimeout.TotalMilliseconds)),
        };
}
#endif
