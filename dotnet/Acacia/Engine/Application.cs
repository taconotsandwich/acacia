namespace Acacia.Engine;

/// <summary>Provides global application state and lifecycle control.</summary>
public static class Application
{
    /// <summary>The main runtime window.</summary>
    public static Window MainWindow => Window.Main;

    /// <summary>Whether the engine is currently in play mode.</summary>
    public static bool IsPlaying => Time.TimeScale > 0f;

    /// <summary>Request the application to quit.</summary>
    public static void Quit(int exitCode = 0) => Environment.Exit(exitCode);
}
