#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Runtime.InteropServices;

namespace Acacia.Engine.Http;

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

    internal readonly HttpServerStats ToManaged() =>
        new(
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
            PeakPendingBytes
        );
}
#endif
