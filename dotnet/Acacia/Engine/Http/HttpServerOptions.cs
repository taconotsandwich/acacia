#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

public sealed record HttpServerOptions
{
    public bool Required { get; init; } = true;
    public string Host { get; init; } = "127.0.0.1";
    public ushort Port { get; init; } = 8080;
    public int MaxRequestTargetBytes { get; init; } = 8 * 1024;
    public int MaxRequestHeaders { get; init; } = 64;
    public int MaxRequestHeaderBytes { get; init; } = 32 * 1024;
    public int MaxConcurrentRequests { get; init; } = 2048;
    public int MaxPendingRequests { get; init; } = 1024;
    public long MaxPendingBytes { get; init; } = 32L * 1024 * 1024;
    public int MaxConnections { get; init; } = 4096;
    public int MaxPendingWorldRequests { get; init; } = 256;
    public int MaxWorldRequestsPerPump { get; init; } = 64;
    public long MaxWorldWorkBytesPerPump { get; init; } = 4L * 1024 * 1024;
    public int MaxRequestBodyBytes { get; init; } = 1024 * 1024;
    public int MaxResponseHeaders { get; init; } = 64;
    public int MaxResponseHeaderBytes { get; init; } = 32 * 1024;
    public int MaxResponseBodyBytes { get; init; } = 4 * 1024 * 1024;
    public TimeSpan RequestTimeout { get; init; } = TimeSpan.FromSeconds(30);
    public TimeSpan ShutdownTimeout { get; init; } = TimeSpan.FromSeconds(5);
    public IServiceProvider? Services { get; init; }

    internal void Validate()
    {
        if (string.IsNullOrWhiteSpace(Host))
            throw new ArgumentException("HTTP server host must not be empty.", nameof(Host));
        if (MaxRequestTargetBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxRequestTargetBytes));
        if (MaxRequestHeaders <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxRequestHeaders));
        if (MaxRequestHeaderBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxRequestHeaderBytes));
        if (MaxConcurrentRequests <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxConcurrentRequests));
        if (MaxPendingRequests <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxPendingRequests));
        if (MaxPendingBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxPendingBytes));
        if (MaxConnections <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxConnections));
        if (MaxPendingWorldRequests <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxPendingWorldRequests));
        if (MaxWorldRequestsPerPump <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxWorldRequestsPerPump));
        if (MaxWorldWorkBytesPerPump <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxWorldWorkBytesPerPump));
        if (MaxRequestBodyBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxRequestBodyBytes));
        if (MaxResponseHeaders <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxResponseHeaders));
        if (MaxResponseHeaderBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxResponseHeaderBytes));
        if (MaxResponseBodyBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxResponseBodyBytes));
        if (RequestTimeout <= TimeSpan.Zero || RequestTimeout == Timeout.InfiniteTimeSpan)
            throw new ArgumentOutOfRangeException(nameof(RequestTimeout));
        if (ShutdownTimeout <= TimeSpan.Zero || ShutdownTimeout == Timeout.InfiniteTimeSpan)
            throw new ArgumentOutOfRangeException(nameof(ShutdownTimeout));
    }
}
#endif
