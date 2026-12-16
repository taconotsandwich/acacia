namespace Acacia.Engine;

internal static class AudioPlugins
{
    /// <summary>Load an explicitly selected native library. Its code must be trusted.
    /// All factories are registered together after ABI and metadata validation.</summary>
    public static unsafe AudioPlugin Load(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        if (path.Contains('\0'))
            throw new ArgumentException("Plugin paths cannot contain NUL.", nameof(path));
        if (OperatingSystem.IsBrowser())
            throw new PlatformNotSupportedException("Native audio libraries cannot be loaded in the browser.");
        byte[] bytes = RuntimeReferenceGuards.GetUtf8Bytes(path, nameof(path));
        ulong id;
        fixed (byte* text = bytes)
            AudioInterop.Check(
                NativeMethods.acacia_audio_plugin_load((IntPtr)text, bytes.Length, (IntPtr)(&id)),
                "Audio plugin load failed"
            );
        return new AudioPlugin(id);
    }

    public static unsafe AudioPlugin[] List()
    {
        int count = NativeMethods.acacia_audio_plugin_get_count();
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio plugin enumeration failed"));
        var plugins = new AudioPlugin[count];
        for (int index = 0; index < count; index++)
        {
            ulong id;
            AudioInterop.Check(
                NativeMethods.acacia_audio_plugin_get_at((uint)index, (IntPtr)(&id)),
                "Audio plugin enumeration failed"
            );
            plugins[index] = new AudioPlugin(id);
        }
        return plugins;
    }
}
