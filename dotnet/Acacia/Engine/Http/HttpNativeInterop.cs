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

internal static partial class HttpNativeMethods
{
    private const string LibraryName = "acacia_http";

    static HttpNativeMethods()
    {
        NativeLibraryResolver.EnsureInstalled();
    }

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_register_route(
        byte* methodPtr,
        int methodLen,
        byte* templatePtr,
        int templateLen,
        byte execution,
        out ulong routeId);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_clear_routes();

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_start(
        byte* bindAddressPtr,
        int bindAddressLen,
        ref FfiHttpServerConfig config,
        ref FfiHttpStartInfo info);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_stop();

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_begin_stop();

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_report_fatal_error(
        byte* message,
        int messageLength);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_set_ready(byte ready);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_bound_address(
        byte* output,
        ulong capacity,
        out ulong required);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_stats(ref FfiHttpStats stats);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_request_probe(ref FfiHttpRequestProbe probe);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_request_copy(
        ulong generation,
        ulong requestId,
        byte* output,
        ulong capacity,
        out ulong written);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_aborted_drain(
        FfiHttpRequestAborted* output,
        ulong capacity,
        out ulong written);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_complete(
        ulong generation,
        ulong requestId,
        ushort status,
        byte* headerFrame,
        ulong headerFrameLength,
        byte* body,
        ulong bodyLength);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_register_pump_callback(nint callback);

    [LibraryImport(LibraryName, EntryPoint = "acacia_get_last_error")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial int acacia_http_get_last_error(byte* output, int capacity);

    [LibraryImport(LibraryName, EntryPoint = "acacia_clear_error")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_http_clear_error();
}
#endif
