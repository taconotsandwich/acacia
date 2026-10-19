using System.Runtime.InteropServices;
using System.Text.Json;
using Acacia.Editor.Windows;

namespace Acacia.Editor;

public static partial class EditorPluginBootstrap
{
    [ThreadStatic]
    private static byte[]? startupError;

    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupError))]
    public static unsafe int ReadStartupError(byte* output, int capacity)
    {
        var bytes = startupError;
        if (bytes is null) return 0;
        if (output is null && capacity == 0) return bytes.Length;
        if (output is null || capacity < bytes.Length) return -1;
        bytes.CopyTo(new Span<byte>(output, capacity));
        startupError = null;
        return bytes.Length;
    }

    [ThreadStatic]
    private static nint startupHostCallback;

    [UnmanagedCallersOnly(EntryPoint = nameof(BindStartupHost))]
    public static void BindStartupHost(nint callback) => startupHostCallback = callback;

    [ThreadStatic]
    private static byte[]? windowSnapshot;

    [ThreadStatic]
    private static byte[]? overlaySnapshot;

    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupWindows))]
    public static unsafe int ReadStartupWindows(byte* output, int capacity) =>
        ReadStartupSnapshot(
            output,
            capacity,
            ref windowSnapshot,
            _ => JsonSerializer.SerializeToUtf8Bytes(EditorWindowRegistry.GetOpenWindows()),
            "window");

    /// <summary>
    /// Read the live overlays of every open viewport as camelCase JSON
    /// <c>[{viewport, id, visible}]</c>: first with a null buffer for the size,
    /// then with a buffer that size.
    /// </summary>
    [UnmanagedCallersOnly(EntryPoint = nameof(ReadStartupOverlays))]
    public static unsafe int ReadStartupOverlays(byte* output, int capacity) =>
        ReadStartupSnapshot(
            output,
            capacity,
            ref overlaySnapshot,
            session => JsonSerializer.SerializeToUtf8Bytes(session.Overlays.Snapshot(), JsonOptions),
            "overlay");

    private static unsafe int ReadStartupSnapshot(
        byte* output,
        int capacity,
        ref byte[]? snapshot,
        Func<EditorPluginStartupSession, byte[]> take,
        string what)
    {
        try
        {
            if (output is null && capacity == 0)
            {
                startupError = null;
                byte[]? taken = null;
                lock (StartupGate)
                {
                    var session = startupSession
                        ?? throw new InvalidOperationException("No managed editor startup session is loaded.");
                    session.Invoke(() => taken = take(session));
                }
                snapshot = taken!;
                return taken!.Length;
            }

            if (output is null || snapshot is null || capacity < snapshot.Length)
                return -1;
            var bytes = snapshot;
            snapshot = null;
            bytes.CopyTo(new Span<byte>(output, capacity));
            return bytes.Length;
        }
        catch (Exception error)
        {
            snapshot = null;
            startupError = System.Text.Encoding.UTF8.GetBytes(error.ToString());
            Console.Error.WriteLine($"Acacia editor {what} snapshot failed: " + error);
            return -1;
        }
    }
}
