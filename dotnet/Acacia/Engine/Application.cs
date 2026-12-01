using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>Controls when gameplay update phases execute.</summary>
public enum FrameUpdateMode : byte
{
    Continuous = 0,
    OnDemand = 1,
}

/// <summary>Controls when rendering phases execute and a frame is presented.</summary>
public enum FrameRenderMode : byte
{
    Continuous = 0,
    OnDemand = 1,
}

/// <summary>Provides global application state and lifecycle control.</summary>
public static class Application
{
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_WINDOW
    /// <summary>The main runtime window.</summary>
    public static Window MainWindow => Window.Main;
#endif

    private static int s_quitRequested;

    /// <summary>Whether the engine is currently in play mode.</summary>
    public static bool IsPlaying
    {
        get
        {
            if (!ManagedServiceStartGate.IsActive || Volatile.Read(ref s_quitRequested) != 0)
                return false;
            try
            {
                return NativeMethods.acacia_application_is_exited() == 0;
            }
            catch (DllNotFoundException)
            {
                return true;
            }
        }
    }

    internal static void ResetPlayStateForExit() => Volatile.Write(ref s_quitRequested, 0);

    /// <summary>Whether gameplay update phases run continuously or on demand.</summary>
    public static FrameUpdateMode UpdateMode
    {
        get
        {
            var mode = (FrameUpdateMode)NativeMethods.acacia_application_get_frame_update_mode();
            EnumGuards.ThrowIfUndefined(mode, nameof(UpdateMode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFrameRequestFailed(
                NativeMethods.acacia_application_set_frame_update_mode((byte)value),
                "Failed to set frame update mode");
        }
    }

    /// <summary>Whether rendering runs continuously or on demand.</summary>
    public static FrameRenderMode RenderMode
    {
        get
        {
            var mode = (FrameRenderMode)NativeMethods.acacia_application_get_frame_render_mode();
            EnumGuards.ThrowIfUndefined(mode, nameof(RenderMode));
            return mode;
        }
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            ThrowIfFrameRequestFailed(
                NativeMethods.acacia_application_set_frame_render_mode((byte)value),
                "Failed to set frame render mode");
        }
    }

    /// <summary>Request one gameplay update when updates are on demand.</summary>
    public static void RequestUpdate() => ThrowIfFrameRequestFailed(
        NativeMethods.acacia_application_request_update(),
        "Failed to request an application update");

    /// <summary>Request one rendered frame when rendering is on demand.</summary>
    public static void RequestRender() => ThrowIfFrameRequestFailed(
        NativeMethods.acacia_application_request_render(),
        "Failed to request application rendering");

    /// <summary>Request one gameplay update and one rendered frame.</summary>
    public static void RequestFrame() => ThrowIfFrameRequestFailed(
        NativeMethods.acacia_application_request_frame(),
        "Failed to request an application frame");

    /// <summary>The native library payload directory for the current player or editor-play session.</summary>
    /// <remarks>This reports the desktop payload location, which may not exist when no payload has been staged. Browser players return an empty string.</remarks>
    public static string NativeLibraryDirectory
    {
        get
        {
#if ACACIA_BROWSER
            return string.Empty;
#else
            return ReadNativeDirectory(NativeMethods.acacia_application_native_library_directory);
#endif
        }
    }

    /// <summary>The native resource payload directory for the current player or editor-play session.</summary>
    /// <remarks>This reports the desktop payload location, which may not exist when no payload has been staged. Browser players return an empty string.</remarks>
    public static string NativeResourceDirectory
    {
        get
        {
#if ACACIA_BROWSER
            return string.Empty;
#else
            return ReadNativeDirectory(NativeMethods.acacia_application_native_resource_directory);
#endif
        }
    }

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
        Volatile.Write(ref s_quitRequested, 1);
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

    private static void ThrowIfFrameRequestFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(message, status));
    }

    internal static unsafe string ReadNativeDirectory(Func<IntPtr, int, int> read)
    {
        ArgumentNullException.ThrowIfNull(read);

        int required = read(IntPtr.Zero, 0);
        if (required == int.MinValue)
            throw new InvalidOperationException("Native application path query failed.");
        if (required == 0)
            return string.Empty;

        int length = Math.Abs(required);
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            int written = read((IntPtr)ptr, bytes.Length);
            if (written < 0)
                throw new InvalidOperationException("Native application path query failed.");
            if (written != bytes.Length)
                throw new InvalidOperationException("Native application path buffer contract was violated.");
            return RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
        }
    }
}

internal static partial class NativeMethods
{
#if !ACACIA_BROWSER
    [LibraryImport(BindgenLibName, EntryPoint = "acacia_application_native_library_directory")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int acacia_application_native_library_directory_native(IntPtr out_buf, int out_capacity);

    internal static int acacia_application_native_library_directory(IntPtr out_buf, int out_capacity)
    {
        if (!FfiCallProfiler.Enabled)
        {
            return acacia_application_native_library_directory_native(out_buf, out_capacity);
        }
        var __ffiStart = FfiCallProfiler.GetTimestamp();
        try
        {
            return acacia_application_native_library_directory_native(out_buf, out_capacity);
        }
        finally
        {
            FfiCallProfiler.Record("Other", FfiCallMode.Direct, "acacia_application_native_library_directory", __ffiStart);
        }
    }

    [LibraryImport(BindgenLibName, EntryPoint = "acacia_application_native_resource_directory")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static partial int acacia_application_native_resource_directory_native(IntPtr out_buf, int out_capacity);

    internal static int acacia_application_native_resource_directory(IntPtr out_buf, int out_capacity)
    {
        if (!FfiCallProfiler.Enabled)
        {
            return acacia_application_native_resource_directory_native(out_buf, out_capacity);
        }
        var __ffiStart = FfiCallProfiler.GetTimestamp();
        try
        {
            return acacia_application_native_resource_directory_native(out_buf, out_capacity);
        }
        finally
        {
            FfiCallProfiler.Record("Other", FfiCallMode.Direct, "acacia_application_native_resource_directory", __ffiStart);
        }
    }
#endif
}
