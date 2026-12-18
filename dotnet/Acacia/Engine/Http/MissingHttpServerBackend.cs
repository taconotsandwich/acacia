#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal sealed class MissingHttpServerBackend : IHttpServerBackend
{
    public ValueTask<HttpBackendBinding> StartAsync(
        HttpServerOptions options,
        IReadOnlyList<HttpBackendRoute> routes,
        HttpBackendDispatcher dispatcher,
        HttpWorldPump worldPump,
        CancellationToken cancellationToken
    )
    {
        _ = options;
        _ = routes;
        _ = dispatcher;
        _ = worldPump;
        _ = cancellationToken;
        throw new PlatformNotSupportedException(
            "ServerHttp requires an `acacia build --role server` binary with the acacia-http-server package."
        );
    }

    public ValueTask StopAsync(CancellationToken cancellationToken)
    {
        _ = cancellationToken;
        return ValueTask.CompletedTask;
    }

    public bool AbandonAfterNativeStop() => true;

    public bool QuiesceForPlayExit() => true;

    public void SetReady(bool ready)
    {
        _ = ready;
        throw new PlatformNotSupportedException(
            "ServerHttp requires an `acacia build --role server` binary with the acacia-http-server package."
        );
    }

    public HttpServerStats GetStats() => HttpServerStats.Empty;

    public void ReportFatalStartupFailure(string message)
    {
        _ = message;
    }

    public ValueTask DisposeAsync() => ValueTask.CompletedTask;
}
#endif
