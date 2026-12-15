#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
namespace Acacia.Engine.Http;

public static class ServerHttp
{
    private static readonly HttpServer s_default = new();

    public static HttpRouteGroup Routes => s_default.Routes;
    public static HttpServerStatus Status => s_default.Status;
    public static HttpServerStats Stats => s_default.Stats;
    public static HttpServerState State => s_default.State;
    public static bool IsRunning => s_default.IsRunning;
    public static bool IsReady => s_default.IsReady;

    public static HttpRouteGroup Group(string prefix) => s_default.Group(prefix);

    public static void UseMiddleware(HttpMiddleware middleware) => s_default.UseMiddleware(middleware);

    public static HttpRoute Map(
        string method,
        string pattern,
        Func<HttpContext, HttpResult> handler) =>
        s_default.Map(method, pattern, handler);

    public static HttpRoute Map(
        string method,
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        s_default.Map(method, pattern, handler);

    public static HttpRoute MapWorld(
        string method,
        string pattern,
        Func<HttpContext, HttpResult> handler) =>
        s_default.MapWorld(method, pattern, handler);

    public static HttpRoute MapGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        s_default.MapGet(pattern, handler);

    public static HttpRoute MapGet(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        s_default.MapGet(pattern, handler);

    public static HttpRoute MapPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        s_default.MapPost(pattern, handler);

    public static HttpRoute MapPost(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        s_default.MapPost(pattern, handler);

    public static HttpRoute MapPut(string pattern, Func<HttpContext, HttpResult> handler) =>
        s_default.MapPut(pattern, handler);

    public static HttpRoute MapPut(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        s_default.MapPut(pattern, handler);

    public static HttpRoute MapPatch(string pattern, Func<HttpContext, HttpResult> handler) =>
        s_default.MapPatch(pattern, handler);

    public static HttpRoute MapPatch(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        s_default.MapPatch(pattern, handler);

    public static HttpRoute MapDelete(string pattern, Func<HttpContext, HttpResult> handler) =>
        s_default.MapDelete(pattern, handler);

    public static HttpRoute MapDelete(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        s_default.MapDelete(pattern, handler);

    public static HttpRoute MapWorldGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        s_default.MapWorldGet(pattern, handler);

    public static HttpRoute MapWorldPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        s_default.MapWorldPost(pattern, handler);

    public static HttpRoute MapGet<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler) =>
        s_default.MapGet(pattern, handler);

    public static HttpRoute MapGet<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        s_default.MapGet(pattern, handler);

    public static HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler) =>
        s_default.MapPost(pattern, handler);

    public static HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        s_default.MapPost(pattern, handler);

    public static HttpRoute MapPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, HttpResult> handler) =>
        s_default.MapPost(pattern, handler);

    public static HttpRoute MapPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        s_default.MapPost(pattern, handler);

    public static HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler) =>
        s_default.MapPut(pattern, handler);

    public static HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        s_default.MapPut(pattern, handler);

    public static HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler) =>
        s_default.MapPatch(pattern, handler);

    public static HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        s_default.MapPatch(pattern, handler);

    public static HttpRoute MapDelete<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler) =>
        s_default.MapDelete(pattern, handler);

    public static HttpRoute MapDelete<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        s_default.MapDelete(pattern, handler);

    public static HttpRoute MapWorldGet<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler) =>
        s_default.MapWorldGet(pattern, handler);

    public static HttpRoute MapWorldPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler) =>
        s_default.MapWorldPost(pattern, handler);

    public static HttpRoute MapWorldPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, HttpResult> handler) =>
        s_default.MapWorldPost(pattern, handler);

    public static void Start(HttpServerOptions? options = null) => s_default.Start(options);

    public static void Stop() => s_default.Stop();

    public static ValueTask StartAsync(
        HttpServerOptions? options = null,
        CancellationToken cancellationToken = default) =>
        s_default.StartAsync(options, cancellationToken);

    public static ValueTask StopAsync(CancellationToken cancellationToken = default) =>
        s_default.StopAsync(cancellationToken);

    public static void SetReady(bool ready) => s_default.SetReady(ready);

    internal static int PumpWorldRequests() => s_default.PumpWorldRequests();

    internal static int PumpWorldRequests(int maxRequests) =>
        s_default.PumpWorldRequests(maxRequests);

    internal static bool ResetForPlayExit() => HttpServer.ResetAllForPlayExit();

    internal static void ReleaseGameplayAssembly()
    {
        s_default.StopAndResetGameplayRoutesAsync().AsTask().GetAwaiter().GetResult();
    }
}
#endif
