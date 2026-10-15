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
    private static readonly Dictionary<string, CachedGetter?> Getters = new(StringComparer.Ordinal);

    /// <summary>
    /// Returns the last error message the named plugin recorded on the CURRENT
    /// thread, or <c>null</c> if the plugin recorded none, is not registered, or
    /// does not export the error symbol. The plugin name is the project key
    /// passed to <c>NativeLibraryResolver.RegisterPluginLibrary</c>.
    /// </summary>
    public static string? GetLastError(string pluginName)
    {
        lock (Gate)
        {
            CachedGetter? resolved = ResolveGetter(pluginName);
            if (resolved is null)
                return null;
            unsafe
            {
                var getter = (delegate* unmanaged[Cdecl]<IntPtr>)resolved.Function;
                IntPtr strPtr = getter();
                if (strPtr == IntPtr.Zero)
                    return null;

                // The plugin also owns the returned buffer. Keep its image alive
                // until the UTF8 copy finishes, before allowing cache retirement.
                string? message = Marshal.PtrToStringUTF8(strPtr);
                return string.IsNullOrEmpty(message) ? null : message;
            }
        }
    }

    // Called with Gate held through the native invocation and message copy.
    private static CachedGetter? ResolveGetter(string pluginName)
    {
        if (Getters.TryGetValue(pluginName, out CachedGetter? cached))
            return cached;

        CachedGetter? getter = null;
        if (NativeLibraryResolver.TryGetPluginPath(pluginName, out string? path) && path != null)
        {
            bool owned = path != "@main";
            IntPtr handle;
            if (owned)
                NativeLibrary.TryLoad(path, out handle);
            else
                handle = NativeLibrary.GetMainProgramHandle();

            if (handle != IntPtr.Zero)
            {
                try
                {
                    if (NativeLibrary.TryGetExport(handle, "acacia_plugin_get_last_error", out IntPtr export))
                        getter = new CachedGetter(export, owned ? handle : IntPtr.Zero);
                }
                finally
                {
                    if (getter is null && owned)
                        NativeLibrary.Free(handle);
                }
            }
        }
        Getters[pluginName] = getter;
        return getter;
    }

    internal static void ClearCachedGetter(string pluginName)
    {
        lock (Gate)
        {
            if (Getters.Remove(pluginName, out CachedGetter? getter))
                getter?.Dispose();
        }
    }

    private sealed class CachedGetter(IntPtr function, IntPtr ownedHandle) : IDisposable
    {
        private IntPtr handle = ownedHandle;

        internal IntPtr Function { get; } = function;

        public void Dispose()
        {
            IntPtr retired = handle;
            handle = IntPtr.Zero;
            if (retired != IntPtr.Zero)
                NativeLibrary.Free(retired);
        }
    }
}
