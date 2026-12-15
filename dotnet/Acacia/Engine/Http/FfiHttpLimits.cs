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
#endif
