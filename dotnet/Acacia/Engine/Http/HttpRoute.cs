#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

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

    public HttpRoute UseMiddleware(HttpMiddleware middleware)
    {
        ArgumentNullException.ThrowIfNull(middleware);
        _server.MutateRoutes(Definition.RouteEpoch, () => Definition.Middleware.Add(middleware));
        return this;
    }
}
#endif
