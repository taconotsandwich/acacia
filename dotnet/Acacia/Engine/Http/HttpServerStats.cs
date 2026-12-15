#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

public sealed record HttpServerStats(
    ulong Generation,
    ulong AcceptedConnections,
    ulong ActiveConnections,
    ulong RejectedConnections,
    ulong ReceivedRequests,
    ulong AcceptedRequests,
    ulong CompletedRequests,
    ulong RejectedRequests,
    ulong TimedOutRequests,
    ulong AbortedRequests,
    ulong RequestBytes,
    ulong ResponseBytes,
    ulong ActiveRequests,
    ulong PendingRequests,
    ulong PendingBytes,
    ulong QueuedRequests,
    ulong PeakPendingRequests,
    ulong PeakPendingBytes)
{
    internal static readonly HttpServerStats Empty = new(
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
}
#endif
