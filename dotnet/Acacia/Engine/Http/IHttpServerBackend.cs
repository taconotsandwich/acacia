#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal interface IHttpServerBackend : IAsyncDisposable
{
    ValueTask<HttpBackendBinding> StartAsync(
        HttpServerOptions options,
        IReadOnlyList<HttpBackendRoute> routes,
        HttpBackendDispatcher dispatcher,
        HttpWorldPump worldPump,
        CancellationToken cancellationToken
    );

    ValueTask StopAsync(CancellationToken cancellationToken);

    bool QuiesceForPlayExit();

    bool AbandonAfterNativeStop();

    void SetReady(bool ready);

    HttpServerStats GetStats();

    void ReportFatalStartupFailure(string message);
}
#endif
