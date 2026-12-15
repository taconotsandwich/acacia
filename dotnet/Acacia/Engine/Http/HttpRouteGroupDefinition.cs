#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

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
