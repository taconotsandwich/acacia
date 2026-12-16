#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal sealed class HttpRouteDefinition
{
    internal HttpRouteDefinition(
        string method,
        HttpRoutePattern pattern,
        HttpRouteGroupDefinition group,
        HttpHandler? handler,
        WorldHttpHandler? worldHandler
    )
    {
        Method = method;
        Pattern = pattern;
        Group = group;
        Handler = handler;
        WorldHandler = worldHandler;
    }

    internal string Method { get; }
    internal HttpRoutePattern Pattern { get; }
    internal HttpRouteGroupDefinition Group { get; }
    internal int RouteEpoch => Group.RouteEpoch;
    internal HttpHandler? Handler { get; }
    internal WorldHttpHandler? WorldHandler { get; }
    internal List<HttpMiddleware> Middleware { get; } = new();

    internal IReadOnlyList<HttpMiddleware> CollectMiddleware()
    {
        var groups = new Stack<HttpRouteGroupDefinition>();
        for (HttpRouteGroupDefinition? group = Group; group is not null; group = group.Parent)
            groups.Push(group);

        var middleware = new List<HttpMiddleware>();
        while (groups.TryPop(out HttpRouteGroupDefinition? group))
            middleware.AddRange(group.Middleware);
        middleware.AddRange(Middleware);
        return middleware;
    }
}
#endif
