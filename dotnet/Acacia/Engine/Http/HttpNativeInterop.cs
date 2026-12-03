#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Runtime.InteropServices;

namespace Acacia.Engine.Http;

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpLimits
{
    internal ulong MaxRequestTargetBytes;
    internal ulong MaxRequestHeaders;
    internal ulong MaxRequestHeaderBytes;
    internal ulong MaxRequestBodyBytes;
    internal ulong MaxResponseHeaders;
    internal ulong MaxResponseHeaderBytes;
    internal ulong MaxResponseBodyBytes;
    internal ulong MaxPendingRequests;
    internal ulong MaxPendingBytes;
    internal ulong MaxConnections;
    internal ulong MaxConcurrentRequests;
    internal ulong RequestTimeoutMilliseconds;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpServerConfig
{
    internal FfiHttpLimits Limits;
    internal ulong ShutdownGraceMilliseconds;

    internal static FfiHttpServerConfig From(HttpServerOptions options) => new()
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

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpStartInfo
{
    internal ulong Generation;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpRequestProbe
{
    internal ulong Generation;
    internal ulong RequestId;
    internal ulong RequiredBytes;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpRequestAborted
{
    internal ulong Generation;
    internal ulong RequestId;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpStats
{
    internal ulong Generation;
    internal ulong AcceptedConnections;
    internal ulong ActiveConnections;
    internal ulong RejectedConnections;
    internal ulong ReceivedRequests;
    internal ulong AcceptedRequests;
    internal ulong CompletedRequests;
    internal ulong RejectedRequests;
    internal ulong TimedOutRequests;
    internal ulong AbortedRequests;
    internal ulong RequestBytes;
    internal ulong ResponseBytes;
    internal ulong ActiveRequests;
    internal ulong PendingRequests;
    internal ulong PendingBytes;
    internal ulong QueuedRequests;
    internal ulong PeakPendingRequests;
    internal ulong PeakPendingBytes;

    internal readonly HttpServerStats ToManaged() => new(
        Generation,
        AcceptedConnections,
        ActiveConnections,
        RejectedConnections,
        ReceivedRequests,
        AcceptedRequests,
        CompletedRequests,
        RejectedRequests,
        TimedOutRequests,
        AbortedRequests,
        RequestBytes,
        ResponseBytes,
        ActiveRequests,
        PendingRequests,
        PendingBytes,
        QueuedRequests,
        PeakPendingRequests,
        PeakPendingBytes);
}
#endif
