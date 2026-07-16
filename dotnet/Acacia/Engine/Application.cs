using System.Diagnostics;

namespace Acacia.Engine;

/// <summary>Provides global application state and lifecycle control.</summary>
public static class Application
{
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    /// <summary>The main runtime window.</summary>
    public static Window MainWindow => Window.Main;
#endif

    /// <summary>Whether the engine is currently in play mode.</summary>
    public static bool IsPlaying => Time.TimeScale > 0f;

    /// <summary>Request the application to quit.</summary>
    public static void Quit(int exitCode = 0)
    {
        if (OperatingSystem.IsBrowser())
            return;

        StatusCode status = NativeMethods.acacia_application_quit(exitCode);
        if (status != StatusCode.Ok)
        {
            throw new InvalidOperationException(
                NativeErrors.Describe("Failed to request application quit", status));
        }
    }

    /// <summary>Open an external URL using the platform shell.</summary>
    public static void OpenUrl(string url)
    {
        if (!TryOpenUrl(url, out string error))
            throw new InvalidOperationException(error);
    }

    /// <summary>Open an external URL using the platform shell.</summary>
    public static void OpenUrl(Uri url)
    {
        ArgumentNullException.ThrowIfNull(url);
        OpenUrl(url.ToString());
    }

    /// <summary>Try to open an external URL using the platform shell.</summary>
    public static bool TryOpenUrl(string url, out string error)
    {
        error = "";
        if (!Uri.TryCreate(url, UriKind.Absolute, out Uri? uri))
        {
            error = "URL must be absolute.";
            return false;
        }

        return TryOpenUrl(uri, out error);
    }

    /// <summary>Try to open an external URL using the platform shell.</summary>
    public static bool TryOpenUrl(Uri url, out string error)
    {
        ArgumentNullException.ThrowIfNull(url);
        error = "";

        if (OperatingSystem.IsBrowser())
        {
            error = "Opening external URLs is not supported by this runtime.";
            return false;
        }

        try
        {
            using Process? process = Process.Start(ProcessInfoFor(url));
            if (process == null)
            {
                error = "The platform shell did not start a URL opener.";
                return false;
            }
            return true;
        }
        catch (Exception ex)
        {
            error = ex.Message;
            return false;
        }
    }

    private static ProcessStartInfo ProcessInfoFor(Uri url)
    {
        if (OperatingSystem.IsWindows())
        {
            return new ProcessStartInfo(url.ToString())
            {
                UseShellExecute = true,
            };
        }

        string opener = OperatingSystem.IsMacOS() ? "open" : "xdg-open";
        ProcessStartInfo info = new(opener)
        {
            UseShellExecute = false,
        };
        info.ArgumentList.Add(url.ToString());
        return info;
    }
}
