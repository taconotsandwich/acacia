using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Reads the error message a native plugin reported through the engine: from C or
/// C++ with the host's <c>set_error</c>, from Rust with acacia-dylib's
/// <c>set_last_error</c>. Must be called on the SAME thread that made the failed
/// plugin call, because the engine keeps one message per thread.
/// </summary>
public static class PluginError
{
    private static IntPtr hostLastError;

    /// <summary>
    /// Read errors through <paramref name="lastError"/>, for a host that does not
    /// export the engine's symbols: the editor.
    /// </summary>
    internal static unsafe void BindHost(delegate* unmanaged[Cdecl]<byte*> lastError) =>
        hostLastError = (IntPtr)lastError;

    /// <summary>
    /// Returns the last error message a native plugin recorded on the CURRENT
    /// thread, or <c>null</c> if none has, if <paramref name="pluginName"/> is not
    /// registered, or if this process has no plugin host. The plugin name is the
    /// project key passed to <c>NativeLibraryResolver.RegisterPluginLibrary</c>.
    /// </summary>
    public static string? GetLastError(string pluginName)
    {
        if (!NativeLibraryResolver.TryGetPluginPath(pluginName, out _))
            return null;
        return ReadLastError();
    }

    /// <summary>
    /// The last error the engine recorded for a native plugin on the CURRENT thread,
    /// or <c>null</c> if none, or if this process has no plugin host.
    /// </summary>
    internal static string? ReadLastError()
    {
        IntPtr export = hostLastError;
        if (export == IntPtr.Zero)
        {
            IntPtr engine = NativeLibraryResolver.EngineLibraryHandle();
            if (engine == IntPtr.Zero
                || !NativeLibrary.TryGetExport(engine, "acacia_plugin_last_error", out export))
            {
                return null;
            }
        }

        unsafe
        {
            var getter = (delegate* unmanaged[Cdecl]<IntPtr>)export;
            string? message = Marshal.PtrToStringUTF8(getter());
            return string.IsNullOrEmpty(message) ? null : message;
        }
    }
}
