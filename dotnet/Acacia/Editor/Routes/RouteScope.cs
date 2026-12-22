namespace Acacia.Editor.Routes;

/// <summary>What a route acts on.</summary>
public enum RouteScope
{
    /// <summary>The launcher's own state and the editors it starts.</summary>
    Launcher,

    /// <summary>A project folder, open in an editor or not.</summary>
    Project,

    /// <summary>The state of one open project, in a headed or a headless editor.</summary>
    Session,

    /// <summary>The windows of a headed editor.</summary>
    Window,
}
