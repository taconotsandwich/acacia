#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Collections.ObjectModel;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

internal delegate ValueTask<HttpResult> HttpHandler(HttpContext context);

internal delegate HttpResult WorldHttpHandler(HttpContext context);

public delegate ValueTask<HttpResult> HttpNext(HttpContext context);

public delegate ValueTask<HttpResult> HttpMiddleware(HttpContext context, HttpNext next);

public sealed class HttpRoute
{
    private readonly HttpServer _server;
    internal readonly HttpRouteDefinition Definition;

    internal HttpRoute(HttpServer server, HttpRouteDefinition definition)
    {
        _server = server;
        Definition = definition;
    }

    public string Method => Definition.Method;
    public string Pattern => Definition.Pattern.Template;
    public bool UsesWorld => Definition.WorldHandler is not null;

    public HttpRoute Use(HttpMiddleware middleware)
    {
        ArgumentNullException.ThrowIfNull(middleware);
        _server.MutateRoutes(Definition.RouteEpoch, () => Definition.Middleware.Add(middleware));
        return this;
    }
}

public sealed class HttpRouteGroup
{
    private readonly HttpServer _server;
    internal readonly HttpRouteGroupDefinition Definition;

    internal HttpRouteGroup(HttpServer server, HttpRouteGroupDefinition definition)
    {
        _server = server;
        Definition = definition;
    }

    public string Prefix => Definition.Prefix;

    public HttpRouteGroup Group(string prefix)
    {
        string combined = HttpRoutePattern.Combine(Definition.Prefix, prefix);
        var definition = new HttpRouteGroupDefinition(combined, Definition, Definition.RouteEpoch);
        _server.MutateRoutes(Definition.RouteEpoch, () => Definition.Children.Add(definition));
        return new HttpRouteGroup(_server, definition);
    }

    public HttpRouteGroup Use(HttpMiddleware middleware)
    {
        ArgumentNullException.ThrowIfNull(middleware);
        _server.MutateRoutes(Definition.RouteEpoch, () => Definition.Middleware.Add(middleware));
        return this;
    }

    public HttpRoute Map(
        string method,
        string pattern,
        Func<HttpContext, HttpResult> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        return AddRoute(
            method,
            pattern,
            context => ValueTask.FromResult(handler(context)),
            null);
    }

    public HttpRoute Map(
        string method,
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        return AddRoute(
            method,
            pattern,
            context => handler(context, context.RequestAborted),
            null);
    }

    public HttpRoute MapWorld(
        string method,
        string pattern,
        Func<HttpContext, HttpResult> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        return AddRoute(method, pattern, null, new WorldHttpHandler(handler));
    }

    public HttpRoute MapGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("GET", pattern, handler);

    public HttpRoute MapGet(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("GET", pattern, handler);

    public HttpRoute MapPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("POST", pattern, handler);

    public HttpRoute MapPost(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("POST", pattern, handler);

    public HttpRoute MapPut(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("PUT", pattern, handler);

    public HttpRoute MapPut(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("PUT", pattern, handler);

    public HttpRoute MapPatch(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("PATCH", pattern, handler);

    public HttpRoute MapPatch(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("PATCH", pattern, handler);

    public HttpRoute MapDelete(string pattern, Func<HttpContext, HttpResult> handler) =>
        Map("DELETE", pattern, handler);

    public HttpRoute MapDelete(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Map("DELETE", pattern, handler);

    public HttpRoute MapWorldGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        MapWorld("GET", pattern, handler);

    public HttpRoute MapWorldPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        MapWorld("POST", pattern, handler);

    public HttpRoute MapGet<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapGet(pattern, context => HttpResults.Json(handler(context), responseType));
    }

    public HttpRoute MapGet<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapGet(pattern, async (context, cancellationToken) => HttpResults.Json(
            await handler(context, cancellationToken).ConfigureAwait(false),
            responseType));
    }

    public HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPost(pattern, context =>
            InvokeJson(context, requestType, request =>
                HttpResults.Json(handler(request, context), responseType)));
    }

    public HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPost(pattern, (context, _) => InvokeJsonAsync(
            context,
            requestType,
            async request => HttpResults.Json(
                await handler(request, context, context.RequestAborted).ConfigureAwait(false),
                responseType)));
    }

    public HttpRoute MapPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, HttpResult> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        return MapPost(pattern, context =>
            InvokeJson(context, requestType, request => handler(request, context)));
    }

    public HttpRoute MapPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<HttpResult>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        return MapPost(pattern, (context, _) => InvokeJsonAsync(
            context,
            requestType,
            request => handler(request, context, context.RequestAborted)));
    }

    public HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPut(pattern, context =>
            InvokeJson(context, requestType, request =>
                HttpResults.Json(handler(request, context), responseType)));
    }

    public HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPut(pattern, (context, _) => InvokeJsonAsync(
            context,
            requestType,
            async request => HttpResults.Json(
                await handler(request, context, context.RequestAborted).ConfigureAwait(false),
                responseType)));
    }

    public HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPatch(pattern, context =>
            InvokeJson(context, requestType, request =>
                HttpResults.Json(handler(request, context), responseType)));
    }

    public HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapPatch(pattern, (context, _) => InvokeJsonAsync(
            context,
            requestType,
            async request => HttpResults.Json(
                await handler(request, context, context.RequestAborted).ConfigureAwait(false),
                responseType)));
    }

    public HttpRoute MapDelete<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapDelete(pattern, context => HttpResults.Json(handler(context), responseType));
    }

    public HttpRoute MapDelete<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapDelete(pattern, async (context, cancellationToken) => HttpResults.Json(
            await handler(context, cancellationToken).ConfigureAwait(false),
            responseType));
    }

    public HttpRoute MapWorldGet<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapWorldGet(pattern, context => HttpResults.Json(handler(context), responseType));
    }

    public HttpRoute MapWorldPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        JsonTypeInfo<TResponse> responseType = HttpTypeRegistry.Get<TResponse>();
        return MapWorldPost(pattern, context => InvokeJson(
            context,
            requestType,
            request => HttpResults.Json(handler(request, context), responseType)));
    }

    public HttpRoute MapWorldPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, HttpResult> handler)
    {
        ArgumentNullException.ThrowIfNull(handler);
        JsonTypeInfo<TRequest> requestType = HttpTypeRegistry.Get<TRequest>();
        return MapWorldPost(pattern, context => InvokeJson(
            context,
            requestType,
            request => handler(request, context)));
    }

    private HttpRoute AddRoute(
        string method,
        string pattern,
        HttpHandler? handler,
        WorldHttpHandler? worldHandler)
    {
        string normalizedMethod = HttpRoutePattern.NormalizeMethod(method);
        string combined = HttpRoutePattern.Combine(Definition.Prefix, pattern);
        var route = new HttpRouteDefinition(
            normalizedMethod,
            HttpRoutePattern.Parse(combined),
            Definition,
            handler,
            worldHandler);
        _server.MutateRoutes(Definition.RouteEpoch, () => _server.AddRoute(route));
        return new HttpRoute(_server, route);
    }

    private static HttpResult InvokeJson<TRequest>(
        HttpContext context,
        JsonTypeInfo<TRequest> requestType,
        Func<TRequest, HttpResult> handler)
    {
        if (!HasJsonContentType(context))
            return HttpResults.Status(415);
        try
        {
            TRequest? request = context.ReadJson(requestType);
            return handler(request!);
        }
        catch (JsonException)
        {
            return HttpResults.BadRequest();
        }
        catch (NotSupportedException)
        {
            return HttpResults.BadRequest();
        }
    }

    private static async ValueTask<HttpResult> InvokeJsonAsync<TRequest>(
        HttpContext context,
        JsonTypeInfo<TRequest> requestType,
        Func<TRequest, ValueTask<HttpResult>> handler)
    {
        if (!HasJsonContentType(context))
            return HttpResults.Status(415);
        TRequest? request;
        try
        {
            request = context.ReadJson(requestType);
        }
        catch (JsonException)
        {
            return HttpResults.BadRequest();
        }
        catch (NotSupportedException)
        {
            return HttpResults.BadRequest();
        }
        return await handler(request!).ConfigureAwait(false);
    }

    private static bool HasJsonContentType(HttpContext context)
    {
        if (!context.Request.TryGetHeader("Content-Type", out IReadOnlyList<string>? values)
            || values is null)
        {
            return false;
        }
        foreach (string value in values)
        {
            string mediaType = value.Split(';', 2)[0].Trim();
            if (string.Equals(mediaType, "application/json", StringComparison.OrdinalIgnoreCase)
                || mediaType.StartsWith("application/", StringComparison.OrdinalIgnoreCase)
                    && mediaType.EndsWith("+json", StringComparison.OrdinalIgnoreCase))
            {
                return true;
            }
        }
        return false;
    }
}

internal sealed class HttpRouteGroupDefinition
{
    internal HttpRouteGroupDefinition(
        string prefix,
        HttpRouteGroupDefinition? parent,
        int routeEpoch)
    {
        Prefix = prefix;
        Parent = parent;
        RouteEpoch = routeEpoch;
    }

    internal string Prefix { get; }
    internal HttpRouteGroupDefinition? Parent { get; }
    internal int RouteEpoch { get; }
    internal List<HttpMiddleware> Middleware { get; } = new();
    internal List<HttpRouteGroupDefinition> Children { get; } = new();
}
#endif
