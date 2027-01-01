#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
namespace Acacia.Engine.Http;

public static class ServerHttp
{
    private static readonly HttpServer Default = new();

    public static HttpRouteGroup Routes => Default.Routes;
    public static HttpServerStatus Status => Default.Status;
    internal static HttpServerStats Stats => Default.Stats;
    public static HttpServerState State => Default.State;
    public static bool IsRunning => Default.IsRunning;
    public static bool IsReady => Default.IsReady;

    public static HttpRouteGroup Group(string prefix) => Default.Group(prefix);

    public static void UseMiddleware(HttpMiddleware middleware) => Default.UseMiddleware(middleware);

    public static HttpRoute Map(string method, string pattern, Func<HttpContext, HttpResult> handler) =>
        Default.Map(method, pattern, handler);

    public static HttpRoute Map(
        string method,
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler
    ) => Default.Map(method, pattern, handler);

    public static HttpRoute MapWorld(string method, string pattern, Func<HttpContext, HttpResult> handler) =>
        Default.MapWorld(method, pattern, handler);

    public static HttpRoute MapGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        Default.MapGet(pattern, handler);

    public static HttpRoute MapGet(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler
    ) => Default.MapGet(pattern, handler);

    public static HttpRoute MapPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        Default.MapPost(pattern, handler);

    public static HttpRoute MapPost(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler
    ) => Default.MapPost(pattern, handler);

    public static HttpRoute MapPut(string pattern, Func<HttpContext, HttpResult> handler) =>
        Default.MapPut(pattern, handler);

    public static HttpRoute MapPut(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler
    ) => Default.MapPut(pattern, handler);

    public static HttpRoute MapPatch(string pattern, Func<HttpContext, HttpResult> handler) =>
        Default.MapPatch(pattern, handler);

    public static HttpRoute MapPatch(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler
    ) => Default.MapPatch(pattern, handler);

    public static HttpRoute MapDelete(string pattern, Func<HttpContext, HttpResult> handler) =>
        Default.MapDelete(pattern, handler);

    public static HttpRoute MapDelete(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler
    ) => Default.MapDelete(pattern, handler);

    public static HttpRoute MapWorldGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        Default.MapWorldGet(pattern, handler);

    public static HttpRoute MapWorldPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        Default.MapWorldPost(pattern, handler);

    public static HttpRoute MapGet<TResponse>(string pattern, Func<HttpContext, TResponse> handler) =>
        Default.MapGet(pattern, handler);

    public static HttpRoute MapGet<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler
    ) => Default.MapGet(pattern, handler);

    public static HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler
    ) => Default.MapPost(pattern, handler);

    public static HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler
    ) => Default.MapPost(pattern, handler);

    public static HttpRoute MapPost<TRequest>(string pattern, Func<TRequest, HttpContext, HttpResult> handler) =>
        Default.MapPost(pattern, handler);

    public static HttpRoute MapPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<HttpResult>> handler
    ) => Default.MapPost(pattern, handler);

    public static HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler
    ) => Default.MapPut(pattern, handler);

    public static HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler
    ) => Default.MapPut(pattern, handler);

    public static HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler
    ) => Default.MapPatch(pattern, handler);

    public static HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler
    ) => Default.MapPatch(pattern, handler);

    public static HttpRoute MapDelete<TResponse>(string pattern, Func<HttpContext, TResponse> handler) =>
        Default.MapDelete(pattern, handler);

    public static HttpRoute MapDelete<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler
    ) => Default.MapDelete(pattern, handler);

    public static HttpRoute MapWorldGet<TResponse>(string pattern, Func<HttpContext, TResponse> handler) =>
        Default.MapWorldGet(pattern, handler);

    public static HttpRoute MapWorldPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler
    ) => Default.MapWorldPost(pattern, handler);

    public static HttpRoute MapWorldPost<TRequest>(string pattern, Func<TRequest, HttpContext, HttpResult> handler) =>
        Default.MapWorldPost(pattern, handler);

    /// <summary>Starts the server on the host and port of <paramref name="options"/>.</summary>
    public static void Start(HttpServerOptions options) => Default.Start(options);

    public static void Stop() => Default.Stop();

    /// <summary>Starts the server on the host and port of <paramref name="options"/>.</summary>
    public static ValueTask StartAsync(HttpServerOptions options, CancellationToken cancellationToken = default) =>
        Default.StartAsync(options, cancellationToken);

    public static ValueTask StopAsync(CancellationToken cancellationToken = default) =>
        Default.StopAsync(cancellationToken);

    public static void SetReady(bool ready) => Default.SetReady(ready);

    internal static int PumpWorldRequests() => Default.PumpWorldRequests();

    internal static int PumpWorldRequests(int maxRequests) => Default.PumpWorldRequests(maxRequests);

    internal static bool ResetForPlayExit() => HttpServer.ResetAllForPlayExit();

    internal static void ReleaseGameplayAssembly()
    {
        Default.StopAndResetGameplayRoutesAsync().AsTask().GetAwaiter().GetResult();
    }
}
#endif
