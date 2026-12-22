namespace Acacia.Editor.Routes;

/// <summary>What running a route does to the state it reaches.</summary>
public enum RouteKind
{
    /// <summary>The route only reads.</summary>
    Query,

    /// <summary>The route may change state.</summary>
    Mutation,
}
