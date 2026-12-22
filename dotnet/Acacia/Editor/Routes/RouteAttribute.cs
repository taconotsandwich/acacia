namespace Acacia.Editor.Routes;

/// <summary>
/// Declares a static editor method as a route that the command line and agents call by
/// <paramref name="name"/>.
/// </summary>
/// <param name="name">
/// The owner, the scope's prefix, then one or two PascalCase segments, as in
/// <c>MyStudio.Editor.Session.Lighting.Bake</c>. The prefix is <c>Launcher</c>, <c>Project</c>,
/// <c>Editor.Session</c> or <c>Editor.Window</c>. The owner <c>Acacia</c> is the engine's own.
/// </param>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false)]
public sealed class RouteAttribute(string name) : Attribute
{
    /// <summary>The name callers use.</summary>
    public string Name { get; } = name;

    /// <summary>What the route acts on.</summary>
    public required RouteScope Scope { get; set; }

    /// <summary>Whether the route only reads or also changes state.</summary>
    public RouteKind Kind { get; set; } = RouteKind.Mutation;

    /// <summary>Whether an agent may list and run the route.</summary>
    public bool Agent { get; set; } = true;

    /// <summary>What the route does, shown in the route list.</summary>
    public string Description { get; set; } = "";
}
