using System.Runtime.InteropServices;

namespace Acacia.Engine;

/// <summary>
/// Reads the optional thread-local error message a native plugin set via
/// acacia-dylib's set_last_error. Must be called on the SAME thread that made
/// the failed plugin call (the message is thread-local in the plugin).
/// </summary>
public static class PluginError
{
    // Cache the resolved getter per plugin so we don't reload/relookup each call.
    private static readonly object Gate = new();
    private static readonly Dictionary<string, IntPtr> Getters = new(StringComparer.Ordinal);

    /// <summary>
    /// Returns the last error message the named plugin recorded on the CURRENT
    /// thread, or <c>null</c> if the plugin recorded none, is not registered, or
    /// does not export the error symbol. The plugin name is the manifest name
    /// passed to <c>NativeLibraryResolver.RegisterPluginLibrary</c>.
    /// </summary>
    public static string? GetLastError(string pluginName)
    {
        IntPtr fn = ResolveGetter(pluginName);
        if (fn == IntPtr.Zero)
            return null;
        unsafe
        {
            var getter = (delegate* unmanaged[Cdecl]<IntPtr>)fn;
            IntPtr strPtr = getter();
            if (strPtr == IntPtr.Zero)
                return null;

            string? message = Marshal.PtrToStringUTF8(strPtr);
            return string.IsNullOrEmpty(message) ? null : message;
        }
    }

    private static IntPtr ResolveGetter(string pluginName)
    {
        lock (Gate)
        {
            if (Getters.TryGetValue(pluginName, out IntPtr cached))
                return cached;
            IntPtr fn = IntPtr.Zero;
            if (NativeLibraryResolver.TryGetPluginPath(pluginName, out string? path) && path != null)
            {
                IntPtr handle = IntPtr.Zero;
                if (path == "@main")
                {
                    handle = NativeLibrary.GetMainProgramHandle();
                }
                else
                {
                    NativeLibrary.TryLoad(path, out handle);
                }

                if (handle != IntPtr.Zero
                    && NativeLibrary.TryGetExport(handle, "acacia_plugin_get_last_error", out IntPtr export))
                {
                    fn = export;
                }
            }
            Getters[pluginName] = fn;
            return fn;
        }
    }

    internal static void ClearCachedGetter(string pluginName)
    {
        lock (Gate)
        {
            Getters.Remove(pluginName);
        }
    }
}
